//! The last step of an export: a finished print, already in the destination's folder, put at
//! the destination in one step, keeping the owner-only mode it was staged with. It replaces
//! only the very file the person confirmed replacing, told apart from another file at the
//! same name by its identity; anywhere else it goes only where nothing is. A filesystem
//! that offers no atomic no-replace install fails the export instead of writing the
//! destination in place, so a partial or default-mode PDF is never visible there. The app's
//! own exports to one destination install one at a time, so a second export that confirmed
//! the same file finds the first's new PDF there and leaves it.

use std::fs::Metadata;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use super::super::{PdfExportError, Reason};

/// Which file is at a path, as observed: another file put there since (a new file renamed over
/// it, or the same file rewritten, unless to the same size with its old modification time put
/// back) has another identity. The page holds it between the save
/// dialog and the export and hands it back unread.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct FileIdentity(String);

/// The identity of what is at `path` now (a symlink is itself, never followed); `None` when
/// nothing is.
pub(crate) fn identity_of(path: &Path) -> io::Result<Option<FileIdentity>> {
    match path.symlink_metadata() {
        Ok(metadata) => Ok(Some(FileIdentity(fingerprint(&metadata)))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Device and inode name the file; size and modification time tell a rewrite in place.
#[cfg(unix)]
fn fingerprint(metadata: &Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!(
        "unix:{}:{}:{}:{}.{}",
        metadata.dev(),
        metadata.ino(),
        metadata.size(),
        metadata.mtime(),
        metadata.mtime_nsec()
    )
}

/// Stable std has no file index on Windows: creation and write times (100 ns ticks), size and
/// attributes tell a new file or a rewrite at the same name.
#[cfg(windows)]
fn fingerprint(metadata: &Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    format!(
        "windows:{}:{}:{}:{}",
        metadata.creation_time(),
        metadata.last_write_time(),
        metadata.file_size(),
        metadata.file_attributes()
    )
}

/// What is at `destination` against what the person confirmed replacing: `Ok(true)` when it
/// is that file, `Ok(false)` when nothing is there, `Exists` when any other file is.
pub(super) fn confirmed(
    destination: &Path,
    replacing: Option<&FileIdentity>,
) -> Result<bool, PdfExportError> {
    match identity_of(destination) {
        Ok(None) => Ok(false),
        Ok(Some(found)) if Some(&found) == replacing => Ok(true),
        Ok(Some(_)) => Err(PdfExportError::new(Reason::Exists)),
        Err(error) => Err(PdfExportError::system(Reason::WriteFailed, error)),
    }
}

/// Puts `source`, a file in `destination`'s folder, at `destination`: over the file there only
/// when it is still `replacing`, otherwise only where nothing is. `source` is gone after a
/// success and may remain after a failure.
pub(super) fn install(
    source: &Path,
    destination: &Path,
    replacing: Option<&FileIdentity>,
) -> Result<(), PdfExportError> {
    let failed = |error: io::Error| PdfExportError::system(Reason::WriteFailed, error);
    let _installing = Installing::lock(destination);
    // Only another app's swap landing between this look and the rename's own lookup,
    // microseconds apart, goes unseen; no OS offers a rename that replaces only a given file.
    if confirmed(destination, replacing)? {
        return std::fs::rename(source, destination).map_err(failed);
    }
    match move_no_replace(source, destination) {
        Ok(true) => Ok(()),
        Ok(false) => Err(PdfExportError::new(Reason::Exists)),
        Err(error) => Err(failed(error)),
    }
}

/// The destinations this app is installing at now, each held from the identity check through
/// the rename: another export to one of them waits.
static INSTALLING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static INSTALLED: Condvar = Condvar::new();

/// Holds one destination (its folder's canonical path and its name, so two spellings of it are
/// one) in `INSTALLING` until dropped.
struct Installing(PathBuf);

impl Installing {
    fn lock(destination: &Path) -> Self {
        let key = match (destination.parent(), destination.file_name()) {
            (Some(folder), Some(name)) => folder
                .canonicalize()
                .map_or_else(|_| destination.to_owned(), |folder| folder.join(name)),
            _ => destination.to_owned(),
        };
        let mut installing = installing();
        while installing.contains(&key) {
            installing = INSTALLED
                .wait(installing)
                .unwrap_or_else(PoisonError::into_inner);
        }
        installing.push(key.clone());
        Self(key)
    }
}

impl Drop for Installing {
    fn drop(&mut self) {
        installing().retain(|held| *held != self.0);
        INSTALLED.notify_all();
    }
}

fn installing() -> MutexGuard<'static, Vec<PathBuf>> {
    INSTALLING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Moves `source` to `destination` in one step only if nothing is there (`Ok(false)` then,
/// both left as they were). A hard link where the filesystem has them, otherwise a no-replace
/// rename (the document portal refuses links but honors one); neither, and it fails.
#[cfg(unix)]
fn move_no_replace(source: &Path, destination: &Path) -> io::Result<bool> {
    match std::fs::hard_link(source, destination) {
        Ok(()) => {
            // Left behind, it is still removed with the export's private folder.
            let _ = std::fs::remove_file(source);
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(_) => rename_no_replace(source, destination),
    }
}

#[cfg(unix)]
fn rename_no_replace(source: &Path, destination: &Path) -> io::Result<bool> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_path = |path: &Path| {
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(ErrorKind::InvalidInput))
    };
    let (from, to) = (c_path(source)?, c_path(destination)?);
    // SAFETY: both are NUL-terminated paths that outlive the call.
    #[cfg(target_os = "linux")]
    let renamed = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    // SAFETY: as above.
    #[cfg(target_os = "macos")]
    let renamed = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    if renamed == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::EEXIST) {
        Ok(false)
    } else {
        Err(error)
    }
}

/// `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` is a rename that refuses a taken name, on
/// every Windows filesystem (FAT and exFAT included).
#[cfg(windows)]
fn move_no_replace(source: &Path, destination: &Path) -> io::Result<bool> {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};
    use windows_core::HSTRING;
    // SAFETY: both strings are NUL-terminated and outlive the call.
    match unsafe {
        MoveFileExW(
            &HSTRING::from(source),
            &HSTRING::from(destination),
            MOVE_FILE_FLAGS(0),
        )
    } {
        Ok(()) => Ok(true),
        Err(error)
            if error.code() == ERROR_FILE_EXISTS.to_hresult()
                || error.code() == ERROR_ALREADY_EXISTS.to_hresult() =>
        {
            Ok(false)
        }
        Err(error) => Err(io::Error::other(error)),
    }
}

/// A copy of `file` in a new hidden owner-only file in `destination`'s folder, written and
/// flushed: for a print staged elsewhere (a document-portal grant lets the app make files
/// beside the chosen one, never a folder), so the last step is still one rename.
pub(super) fn copy_beside(
    file: &Path,
    destination: &Path,
    job: u64,
) -> Result<PathBuf, PdfExportError> {
    let failed = |error: io::Error| PdfExportError::system(Reason::WriteFailed, error);
    let folder = destination.parent().unwrap_or(Path::new("."));
    for attempt in 0..16 {
        let temp = folder.join(format!(
            ".futo-notes-export-{}-{job}-{attempt}.pdf",
            std::process::id()
        ));
        let mut out = match super::private_file().open(&temp) {
            Ok(out) => out,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(failed(error)),
        };
        let copied = std::fs::File::open(file)
            .and_then(|mut source| io::copy(&mut source, &mut out))
            .and_then(|_| out.sync_all());
        drop(out);
        return match copied {
            Ok(()) => Ok(temp),
            Err(error) => {
                remove_file(&temp);
                Err(failed(error))
            }
        };
    }
    Err(PdfExportError::noted(
        Reason::WriteFailed,
        format!("no free name in {}", folder.display()),
    ))
}

/// Removes `file` only, never its folder (the person's).
pub(super) fn remove_file(file: &Path) {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            futo_notes_core::log_to_stderr!(
                "[pdf-export] could not remove {}: {error}",
                file.display()
            );
        }
        _ => {}
    }
}
