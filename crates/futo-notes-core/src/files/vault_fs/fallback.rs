use std::path::{Path, PathBuf};

use super::{context, relative_components, OpenParentError, WriteError};

/// Makes the next temp file vanish before it is installed, as a file-provider
/// agent can take it.
#[cfg(test)]
pub(super) fn take_next_temp() {
    crate::files::atomic_write::take_next_temp();
}

fn make_dir(path: &Path) -> std::io::Result<()> {
    super::refused_create(std::io::ErrorKind::PermissionDenied.into())
        .and_then(|()| std::fs::create_dir(path))
}

/// A parent directory must be a real directory, not a link and not a file.
fn accept_parent(path: &Path, metadata: &std::fs::Metadata) -> Result<(), OpenParentError> {
    if super::is_link(metadata) {
        return Err(OpenParentError::Other(format!(
            "vault parent symlink rejected: {}",
            path.display()
        )));
    }
    if !metadata.is_dir() {
        return Err(OpenParentError::Other(format!(
            "vault parent is not a directory: {}",
            path.display()
        )));
    }
    Ok(())
}

fn checked_path(root: &Path, relative: &str, create: bool) -> Result<PathBuf, OpenParentError> {
    let components = relative_components(relative).map_err(OpenParentError::Other)?;
    let root_metadata = std::fs::symlink_metadata(root).map_err(|error| {
        let message = context("open vault root for", relative, &error);
        if error.kind() == std::io::ErrorKind::NotFound {
            OpenParentError::NotFound(message)
        } else {
            OpenParentError::Other(message)
        }
    })?;
    if super::is_link(&root_metadata) {
        return Err(OpenParentError::Other(
            "vault root symlink rejected".to_owned(),
        ));
    }
    let mut path = root.to_owned();
    for (depth, component) in components[..components.len() - 1].iter().enumerate() {
        path.push(component);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) => accept_parent(&path, &metadata)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                match make_dir(&path) {
                    Ok(()) => {}
                    // A peer writer creating the same folder inside this window
                    // is a race, not a failure — `mkdirat` EEXIST is tolerated
                    // the same way on Unix. Re-stat rather than assume: Unix
                    // reopens with O_DIRECTORY here and fails ENOTDIR if what
                    // landed is not a directory.
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        let metadata = std::fs::symlink_metadata(&path).map_err(|error| {
                            OpenParentError::Other(context(
                                "open created parent for",
                                relative,
                                error,
                            ))
                        })?;
                        accept_parent(&path, &metadata)?;
                    }
                    Err(error) => {
                        super::note_create_failure(&error, depth == 0);
                        return Err(OpenParentError::Other(context(
                            "create parent for",
                            relative,
                            error,
                        )));
                    }
                }
            }
            // The leaf cannot exist when the folder holding it does not. Say
            // ABSENT and let the caller decide: `exists`/`remove`/`rename`
            // answer no, the write paths above pass `create` and make the
            // folder. Reporting a fault here instead is github#48 — the sync
            // engine recorded a permanent per-note failure and pinned its pull
            // cursor for every note in a folder this client did not have yet.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(OpenParentError::NotFound(context(
                    "open parent for",
                    relative,
                    error,
                )))
            }
            Err(error) => {
                return Err(OpenParentError::Other(context(
                    "open parent for",
                    relative,
                    error,
                )))
            }
        }
    }
    path.push(components.last().expect("validated non-empty path"));
    if std::fs::symlink_metadata(&path).is_ok_and(|metadata| super::is_link(&metadata)) {
        return Err(OpenParentError::Other(format!(
            "vault file symlink rejected: {}",
            path.display()
        )));
    }
    Ok(path)
}

/// Resolve for an operation whose answer for a missing parent folder is
/// "nothing there": `Ok(None)`. A real fault still propagates.
fn resolve_or_absent(root: &Path, relative: &str, create: bool) -> Result<Option<PathBuf>, String> {
    match checked_path(root, relative, create) {
        Ok(path) => Ok(Some(path)),
        Err(OpenParentError::NotFound(_)) => Ok(None),
        Err(error) => Err(error.message()),
    }
}

pub(super) fn same_file(left: &Path, right: &Path) -> bool {
    ::same_file::is_same_file(left, right).unwrap_or(false)
}

pub(super) fn read_optional(root: &Path, relative: &str) -> Result<Option<Vec<u8>>, String> {
    super::validate_path(root, relative)?;
    match std::fs::read(root.join(relative)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
#[cfg(test)]
pub(super) fn open_optional(root: &Path, relative: &str) -> Result<Option<std::fs::File>, String> {
    super::validate_path(root, relative)?;
    match std::fs::File::open(root.join(relative)) {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(super) fn create_new(root: &Path, relative: &str, bytes: &[u8]) -> Result<bool, String> {
    crate::files::atomic_write::create_new_atomic_reporting(
        &checked_path(root, relative, true).map_err(OpenParentError::message)?,
        bytes,
        &|error| super::note_create_failure(error, super::in_root(relative)),
    )
}
pub(super) fn create_new_in_existing_parent(
    root: &Path,
    relative: &str,
    bytes: &[u8],
) -> Result<bool, String> {
    crate::files::atomic_write::create_new_atomic_in_existing_parent_reporting(
        &checked_path(root, relative, false).map_err(OpenParentError::message)?,
        bytes,
        &|error| super::note_create_failure(error, super::in_root(relative)),
    )
}
pub(super) fn create_new_strict(root: &Path, relative: &str, bytes: &[u8]) -> Result<bool, String> {
    create_new(root, relative, bytes)
}
pub(super) fn move_no_replace(
    root: &Path,
    source: &str,
    destination: &str,
) -> Result<bool, String> {
    crate::files::move_no_replace(
        &checked_path(root, source, false).map_err(OpenParentError::message)?,
        &checked_path(root, destination, true).map_err(OpenParentError::message)?,
    )
}
pub(super) fn move_no_replace_in_existing_parent(
    root: &Path,
    source: &str,
    destination: &str,
) -> Result<bool, String> {
    crate::files::move_no_replace(
        &checked_path(root, source, false).map_err(OpenParentError::message)?,
        &checked_path(root, destination, false).map_err(OpenParentError::message)?,
    )
}
pub(super) fn move_no_replace_strict(
    root: &Path,
    source: &str,
    destination: &str,
) -> Result<bool, String> {
    move_no_replace(root, source, destination)
}
pub(super) fn rename_case(root: &Path, source: &str, destination: &str) -> Result<(), String> {
    crate::files::rename_through_temp(
        &checked_path(root, source, false).map_err(OpenParentError::message)?,
        &checked_path(root, destination, true).map_err(OpenParentError::message)?,
    )
}
pub(super) fn create_dir_all(root: &Path, relative: &str) -> Result<(), String> {
    checked_path(root, &format!("{relative}/.unused"), true)
        .map(|_| ())
        .map_err(OpenParentError::message)
}

pub(super) fn read(root: &Path, relative: &str) -> Result<Vec<u8>, String> {
    let path = checked_path(root, relative, false).map_err(OpenParentError::message)?;
    std::fs::read(path).map_err(|error| context("read", relative, error))
}

pub(super) fn open_regular_file(root: &Path, relative: &str) -> Result<std::fs::File, String> {
    let path = checked_path(root, relative, false).map_err(OpenParentError::message)?;
    let not_regular = || context("open", relative, "not a regular file");
    // Checked by name first, so a pipe is never opened (that would wait for a
    // writer); the handle is checked again below, since the name can change.
    let named =
        std::fs::symlink_metadata(&path).map_err(|error| context("open", relative, error))?;
    if !named.is_file() || super::is_link(&named) {
        return Err(not_regular());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: open a link or junction itself, never its target.
        options.custom_flags(0x0020_0000);
    }
    let file = options
        .open(&path)
        .map_err(|error| context("open", relative, error))?;
    let opened = file
        .metadata()
        .map_err(|error| context("open", relative, error))?;
    if !opened.is_file() || super::is_link(&opened) {
        return Err(not_regular());
    }
    Ok(file)
}

pub(super) fn write_atomic(root: &Path, relative: &str, bytes: &[u8]) -> Result<(), String> {
    let path = checked_path(root, relative, true).map_err(OpenParentError::message)?;
    crate::files::atomic_write::write_atomic_bytes_reporting(&path, bytes, &|error| {
        super::note_create_failure(error, super::in_root(relative))
    })
}

pub(super) fn remove(root: &Path, relative: &str) -> Result<bool, String> {
    let Some(path) = resolve_or_absent(root, relative, false)? else {
        return Ok(false);
    };
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(context("remove", relative, error)),
    }
}

pub(super) fn rename(root: &Path, source: &str, destination: &str) -> Result<bool, String> {
    // Only the SOURCE side reports absence; the destination is being created,
    // so a missing folder there is made rather than reported.
    let Some(source_path) = resolve_or_absent(root, source, false)? else {
        return Ok(false);
    };
    let destination_path =
        checked_path(root, destination, true).map_err(OpenParentError::message)?;
    match std::fs::rename(source_path, destination_path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(context("rename", source, error)),
    }
}

pub(super) fn exists(root: &Path, relative: &str) -> Result<bool, String> {
    let Some(path) = resolve_or_absent(root, relative, false)? else {
        return Ok(false);
    };
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(context("inspect", relative, error)),
    }
}

pub(super) fn set_mtime_ms(root: &Path, relative: &str, modified_at_ms: i64) -> Result<(), String> {
    let path = checked_path(root, relative, false).map_err(OpenParentError::message)?;
    crate::files::set_file_mtime_ms(&path, modified_at_ms)
}

pub(super) fn sync_parent(_root: &Path, _relative: &str) -> Result<(), String> {
    Ok(())
}
pub(super) fn sync_parent_local(_root: &Path, _relative: &str) -> Result<(), String> {
    Ok(())
}

// The portable writer has no directory fsync to fail on Windows, the one place
// it ships, so every failure here is `Failed`.
pub(super) fn write_atomic_local(
    root: &Path,
    relative: &str,
    bytes: &[u8],
) -> Result<(), WriteError> {
    write_atomic(root, relative, bytes).map_err(WriteError::Failed)
}
pub(super) fn write_atomic_local_in_existing_parent(
    root: &Path,
    relative: &str,
    bytes: &[u8],
) -> Result<(), WriteError> {
    let path =
        checked_path(root, relative, false).map_err(|error| WriteError::Failed(error.message()))?;
    crate::files::atomic_write::write_atomic_bytes_in_existing_parent_reporting(
        &path,
        bytes,
        &|error| super::note_create_failure(error, super::in_root(relative)),
    )
    .map_err(WriteError::Failed)
}
pub(super) fn create_dir(root: &Path, relative: &str) -> Result<(), String> {
    let path = checked_path(root, relative, false).map_err(OpenParentError::message)?;
    make_dir(&path).map_err(|error| {
        super::note_create_failure(&error, super::in_root(relative));
        context("create directory", relative, error)
    })
}
pub(super) fn remove_dir(root: &Path, relative: &str, recursive: bool) -> Result<(), String> {
    let path = checked_path(root, relative, false).map_err(OpenParentError::message)?;
    if recursive {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_dir(path)
    }
    .map_err(|e| e.to_string())
}
pub(super) fn clear(root: &Path) -> Result<(), String> {
    if super::is_link(&std::fs::symlink_metadata(root).map_err(|e| e.to_string())?) {
        return Err("vault root symlink rejected".into());
    }
    let mut failures = Vec::new();
    clear_directory(root, root, "", &mut failures);
    super::cleared(failures)
}

/// Removes every entry of `directory`, the vault folder `folder`, that it can.
/// Returns whether it removed them all; what it kept is in `failures`.
fn clear_directory(
    root: &Path,
    directory: &Path,
    folder: &str,
    failures: &mut Vec<String>,
) -> bool {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) => {
            failures.push(context("list", folder, error));
            return false;
        }
    };
    let mut emptied = true;
    for entry in entries {
        // A failed listing is not trusted to move on: stop with what failed.
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                failures.push(context("list", folder, error));
                return false;
            }
        };
        let relative = super::entry_path(folder, &entry.file_name().to_string_lossy());
        emptied &= clear_entry(root, &entry, &relative, failures);
    }
    emptied
}

/// Removes `entry`, the vault path `relative`: a folder after everything in it,
/// and not at all once it keeps an entry. Returns whether it is gone; what kept
/// it is in `failures`.
fn clear_entry(
    root: &Path,
    entry: &std::fs::DirEntry,
    relative: &str,
    failures: &mut Vec<String>,
) -> bool {
    let path = entry.path();
    let writable = super::writable(root, "remove", &[relative]);
    let removed = entry
        .file_type()
        .map_err(|error| context("remove", relative, error))
        .and_then(|kind| {
            if !kind.is_dir() {
                writable?;
                std::fs::remove_file(&path).map_err(|error| context("remove", relative, error))?;
                return Ok(true);
            }
            // std's remove_dir_all is the hardened Windows removal (it never
            // follows a link inside the folder), but it stops at its first
            // failure: what it leaves is then removed entry by entry.
            let whole = writable
                .clone()
                .and_then(|()| super::writable_tree(root, "remove", relative));
            if whole.is_ok() && std::fs::remove_dir_all(&path).is_ok() {
                return Ok(true);
            }
            if !clear_directory(root, &path, relative, failures) {
                return Ok(false);
            }
            writable?;
            std::fs::remove_dir(&path).map_err(|error| context("remove", relative, error))?;
            Ok(true)
        });
    removed.unwrap_or_else(|error| {
        failures.push(error);
        false
    })
}

pub(super) fn remove_local(root: &Path, relative: &str) -> Result<bool, String> {
    remove(root, relative)
}
pub(super) fn rename_local(root: &Path, source: &str, destination: &str) -> Result<bool, String> {
    rename(root, source, destination)
}
