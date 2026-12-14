#[cfg(any(test, feature = "test-support"))]
use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fs::{
    fsync, mkdirat, open, openat, renameat, unlinkat, AtFlags, FileType, Mode, OFlags,
};

use super::{context, relative_components, OpenParentError};

#[path = "unix/directories.rs"]
mod directories;
#[path = "unix/no_replace.rs"]
mod no_replace;
#[path = "unix/writes.rs"]
mod writes;

pub(super) use directories::{
    clear, create_dir, exists, remove_dir, set_mtime_ms, sync_parent, sync_parent_local,
};
pub(super) use no_replace::{
    create_new, create_new_in_existing_parent, create_new_strict, move_no_replace,
    move_no_replace_in_existing_parent, move_no_replace_strict, rename_case,
};
pub(super) use writes::{
    create_dir_all, remove, remove_local, rename, rename_local, write_atomic, write_atomic_local,
    write_atomic_local_in_existing_parent,
};

// rustix's 32-bit Android statat probes statx, which pre-API-30 seccomp
// kills instead of returning ENOSYS. O_PATH pins the no-follow entry and
// std's Android fstat64 reads its type without that forbidden probe. Linux
// unit tests run this same branch through the shared vault-fs contract suite.
fn entry_type<P: rustix::path::Arg>(directory: &OwnedFd, path: P) -> rustix::io::Result<FileType> {
    #[cfg(any(
        all(target_os = "android", target_pointer_width = "32"),
        all(test, target_os = "linux")
    ))]
    {
        use std::os::unix::fs::MetadataExt;
        let descriptor = openat(
            directory,
            path,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let metadata = File::from(descriptor).metadata().map_err(|error| {
            rustix::io::Errno::from_io_error(&error).unwrap_or(rustix::io::Errno::IO)
        })?;
        Ok(FileType::from_raw_mode(metadata.mode()))
    }
    #[cfg(not(any(
        all(target_os = "android", target_pointer_width = "32"),
        all(test, target_os = "linux")
    )))]
    rustix::fs::statat(directory, path, AtFlags::SYMLINK_NOFOLLOW)
        .map(|metadata| FileType::from_raw_mode(metadata.st_mode))
}

struct Parent {
    directory: OwnedFd,
    leaf: OsString,
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static FAIL_DIRECTORY_SYNC_ON_CALL: Cell<Option<usize>> = const { Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    static FORCE_COPY: Cell<bool> = const { Cell::new(false) };
    static FORCE_BACKUP: Cell<bool> = const { Cell::new(false) };
    static INTERRUPT_AFTER_PARK: Cell<bool> = const { Cell::new(false) };
    static TAKE_NEXT_TEMP: Cell<bool> = const { Cell::new(false) };
}
/// Makes the next temp file vanish before it is installed, as a file-provider
/// agent can take it.
#[cfg(test)]
pub(super) fn take_next_temp() {
    TAKE_NEXT_TEMP.with(|v| v.set(true));
}
#[cfg(test)]
pub(super) fn force_copy() {
    FORCE_COPY.with(|v| v.set(true));
}
#[cfg(test)]
pub(super) fn force_backup(interrupt: bool) {
    FORCE_BACKUP.with(|v| v.set(true));
    INTERRUPT_AFTER_PARK.with(|v| v.set(interrupt));
}

fn sync_directory(directory: &OwnedFd, operation: &str, relative: &str) -> Result<(), String> {
    sync_directory_with(directory, operation, relative, false)
}

/// `sync_directory`, except that with `tolerate_unsupported` a filesystem that
/// has no directory fsync at all (see `is_directory_sync_unsupported`) is
/// logged and passed, while every other failure — EIO, ENOSPC, EDQUOT — still
/// fails: the rename it was meant to make durable may not have reached the disk.
fn sync_directory_with(
    directory: &OwnedFd,
    operation: &str,
    relative: &str,
    tolerate_unsupported: bool,
) -> Result<(), String> {
    #[cfg(any(test, feature = "test-support"))]
    FAIL_DIRECTORY_SYNC_ON_CALL.with(|failure| {
        if let Some(call) = failure.get() {
            if call == 1 {
                failure.set(None);
                return Err(context(
                    operation,
                    relative,
                    std::io::Error::other("injected directory sync failure"),
                ));
            }
            failure.set(Some(call - 1));
        }
        Ok(())
    })?;

    match fsync(directory) {
        Ok(()) => Ok(()),
        Err(error)
            if tolerate_unsupported
                && crate::files::atomic_write::is_directory_sync_unsupported(&error.into()) =>
        {
            report_local_sync(Err(context(operation, relative, error)));
            Ok(())
        }
        Err(error) => Err(context(operation, relative, error)),
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn fail_directory_sync_on_call(call: usize) {
    assert!(call > 0);
    FAIL_DIRECTORY_SYNC_ON_CALL.with(|failure| failure.set(Some(call)));
}

fn open_root(root: &Path) -> Result<OwnedFd, OpenParentError> {
    match open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(directory) => Ok(directory),
        Err(rustix::io::Errno::NOENT) => Err(OpenParentError::NotFound(format!(
            "open vault root {}: no such file or directory",
            root.display()
        ))),
        Err(error) => Err(OpenParentError::Other(format!(
            "open vault root {}: {error}",
            root.display()
        ))),
    }
}

fn open_directory(parent: &OwnedFd, name: &OsStr) -> rustix::io::Result<OwnedFd> {
    openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
}

fn open_parent(root: &Path, relative: &str, create: bool) -> Result<Parent, OpenParentError> {
    open_parent_with_policy(root, relative, create, true)
}

fn open_parent_with_policy(
    root: &Path,
    relative: &str,
    create: bool,
    strict: bool,
) -> Result<Parent, OpenParentError> {
    let components = relative_components(relative).map_err(OpenParentError::Other)?;
    let (leaf, parents) = components
        .split_last()
        .expect("relative_components rejects empty paths");
    let mut directory = open_root(root)?;
    for (depth, component) in parents.iter().enumerate() {
        let next = match open_directory(&directory, component) {
            Ok(next) => next,
            Err(rustix::io::Errno::NOENT) if create => {
                let made = super::refused_create(rustix::io::Errno::ACCESS).and_then(|()| {
                    mkdirat(
                        &directory,
                        *component,
                        Mode::RUSR
                            | Mode::WUSR
                            | Mode::XUSR
                            | Mode::RGRP
                            | Mode::XGRP
                            | Mode::ROTH
                            | Mode::XOTH,
                    )
                });
                match made {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                    Err(error) => {
                        super::note_create_failure(&error.into(), depth == 0);
                        return Err(OpenParentError::Other(context(
                            "create parent for",
                            relative,
                            error,
                        )));
                    }
                }
                open_directory(&directory, component).map_err(|error| {
                    OpenParentError::Other(context("open created parent for", relative, error))
                })?
            }
            Err(rustix::io::Errno::NOENT) => {
                return Err(OpenParentError::NotFound(context(
                    "open parent for",
                    relative,
                    rustix::io::Errno::NOENT,
                )));
            }
            Err(error) => {
                return Err(OpenParentError::Other(context(
                    "open parent for",
                    relative,
                    error,
                )));
            }
        };
        if create {
            let result = sync_directory(
                &directory,
                "sync parent directory before mutation",
                relative,
            );
            if strict {
                result.map_err(OpenParentError::Other)?;
            } else {
                report_local_sync(result);
            }
        }
        directory = next;
    }
    Ok(Parent {
        directory,
        leaf: (*leaf).to_owned(),
    })
}

fn is_symlink(parent: &Parent) -> Result<bool, String> {
    match entry_type(&parent.directory, &parent.leaf) {
        Ok(kind) => Ok(kind == FileType::Symlink),
        Err(rustix::io::Errno::NOENT) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

fn reject_symlink(parent: &Parent, operation: &str, relative: &str) -> Result<(), String> {
    if is_symlink(parent).map_err(|error| context(operation, relative, error))? {
        return Err(format!(
            "{operation} vault path {relative}: symlink rejected"
        ));
    }
    Ok(())
}

fn hidden_name(kind: &str) -> OsString {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    format!(
        ".sf-{kind}-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
    .into()
}

fn create_temp(parent: &Parent, relative: &str) -> Result<(OsString, File), String> {
    for _ in 0..32 {
        let name = hidden_name(crate::files::parked_backup::TEMP_PURPOSE);
        let opened = super::refused_create(rustix::io::Errno::ACCESS).and_then(|()| {
            openat(
                &parent.directory,
                &name,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR | Mode::RGRP | Mode::WGRP | Mode::ROTH | Mode::WOTH,
            )
        });
        match opened {
            Ok(file) => return Ok((name, File::from(file))),
            Err(rustix::io::Errno::EXIST) => continue,
            Err(error) => {
                super::note_create_failure(&error.into(), super::in_root(relative));
                return Err(context("create temporary file for", relative, error));
            }
        }
    }
    Err(format!(
        "create temporary file for vault path {relative}: name allocation exhausted"
    ))
}

/// Writes `bytes` to a fresh temp beside the destination and hands it to
/// `install`. A file-provider agent (iCloud Drive, Dropbox) can take a new temp
/// before it is installed (57a96b55), so a temp that vanished is written once more.
fn write_temp_and_install<T>(
    parent: &Parent,
    relative: &str,
    bytes: &[u8],
    install: impl Fn(&OsStr) -> Result<T, String>,
) -> Result<T, String> {
    let mut retried = false;
    loop {
        let (temp, mut file) = create_temp(parent, relative)?;
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        #[cfg(test)]
        if TAKE_NEXT_TEMP.with(|v| v.replace(false)) {
            let _ = unlinkat(&parent.directory, &temp, AtFlags::empty());
        }
        let result = written
            .map_err(|error| context("write temporary file for", relative, error))
            .and_then(|()| install(&temp));
        let taken = result.is_err()
            && matches!(
                entry_type(&parent.directory, &temp),
                Err(rustix::io::Errno::NOENT)
            );
        let _ = unlinkat(&parent.directory, &temp, AtFlags::empty());
        if !taken || retried {
            return result;
        }
        retried = true;
    }
}

fn install_temp(parent: &Parent, temp: &OsStr, relative: &str, strict: bool) -> Result<(), String> {
    let install = || renameat(&parent.directory, temp, &parent.directory, &parent.leaf);
    #[cfg(test)]
    let install = || {
        if FORCE_BACKUP.with(|v| v.replace(false)) {
            Err(rustix::io::Errno::EXIST)
        } else {
            install()
        }
    };
    match install() {
        Ok(()) => Ok(()),
        Err(rustix::io::Errno::EXIST) => {
            let backup = hidden_name("bak");
            let mut sidecar = backup.clone();
            sidecar.push(".path");
            let sidecar_fd = openat(
                &parent.directory,
                &sidecar,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_raw_mode(0o600),
            )
            .map_err(|e| e.to_string())?;
            let mut sidecar_file = File::from(sidecar_fd);
            use std::os::unix::ffi::OsStrExt;
            sidecar_file
                .write_all(parent.leaf.as_os_str().as_bytes())
                .and_then(|_| sidecar_file.sync_all())
                .map_err(|e| e.to_string())?;
            let result = sync_directory(&parent.directory, "sync backup sidecar", relative);
            if strict {
                result?;
            } else {
                report_local_sync(result);
            }
            renameat(&parent.directory, &parent.leaf, &parent.directory, &backup)
                .map_err(|error| context("park existing destination for", relative, error))?;
            #[cfg(test)]
            if INTERRUPT_AFTER_PARK.with(|v| v.replace(false)) {
                return Err("injected interruption after parking backup".into());
            }
            if let Err(error) = renameat(&parent.directory, temp, &parent.directory, &parent.leaf) {
                let _ = renameat(&parent.directory, &backup, &parent.directory, &parent.leaf);
                return Err(context("install temporary file for", relative, error));
            }
            unlinkat(&parent.directory, &backup, AtFlags::empty())
                .map_err(|error| context("remove parked backup after writing", relative, error))?;
            let _ = unlinkat(&parent.directory, &sidecar, AtFlags::empty());
            Ok(())
        }
        Err(error) => Err(context("install temporary file for", relative, error)),
    }
}

/// Compares stat identities and never opens either path: opening a pipe waits
/// for a writer.
pub(super) fn same_file(left: &Path, right: &Path) -> bool {
    match (std::fs::metadata(left), std::fs::metadata(right)) {
        (Ok(left), Ok(right)) => left.dev() == right.dev() && left.ino() == right.ino(),
        _ => false,
    }
}

pub(super) fn read(root: &Path, relative: &str) -> Result<Vec<u8>, String> {
    let parent = open_parent(root, relative, false).map_err(OpenParentError::message)?;
    let file = openat(
        &parent.directory,
        &parent.leaf,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| context("read", relative, error))?;
    let mut bytes = Vec::new();
    File::from(file)
        .read_to_end(&mut bytes)
        .map_err(|error| context("read", relative, error))?;
    Ok(bytes)
}

pub(super) fn open_regular_file(root: &Path, relative: &str) -> Result<File, String> {
    let parent = open_parent(root, relative, false).map_err(OpenParentError::message)?;
    // NONBLOCK: opening a pipe for reading would otherwise wait for a writer.
    let file = File::from(
        openat(
            &parent.directory,
            &parent.leaf,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| context("open", relative, error))?,
    );
    // std's fstat, not rustix's: see `entry_type` on 32-bit Android.
    let metadata = file
        .metadata()
        .map_err(|error| context("open", relative, error))?;
    if !metadata.is_file() {
        return Err(context("open", relative, "not a regular file"));
    }
    Ok(file)
}

pub(super) fn read_optional(root: &Path, relative: &str) -> Result<Option<Vec<u8>>, String> {
    let Some(mut file) = open_optional(root, relative)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| context("read", relative, error))?;
    Ok(Some(bytes))
}

pub(super) fn open_optional(root: &Path, relative: &str) -> Result<Option<File>, String> {
    let parent = match open_parent(root, relative, false) {
        Ok(parent) => parent,
        Err(OpenParentError::NotFound(_)) => return Ok(None),
        Err(error) => return Err(error.message()),
    };
    match openat(
        &parent.directory,
        &parent.leaf,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => Ok(Some(File::from(file))),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(error) => Err(context("read", relative, error)),
    }
}

// Local operations other than a note write report the committed filesystem effect
// even when directory fsync fails: a create or move has already changed identity,
// so an error would mislead the caller into retrying it. File bytes are still
// fsynced before install. A note write is idempotent and acknowledged as durable,
// so it fails instead (`write_with_policy`). Sync's journal-facing operations
// retain strict directory durability and retry rules.
fn report_local_sync(result: Result<(), String>) {
    if let Err(error) = result {
        crate::log_to_stderr!("local vault directory durability: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A socket cannot be fsynced (EINVAL or ENOTSUP, depending on the OS),
    /// which stands in for a filesystem with no directory fsync.
    fn unsyncable() -> OwnedFd {
        let (socket, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        OwnedFd::from(socket)
    }

    #[test]
    fn a_filesystem_without_directory_fsync_is_tolerated_only_when_asked() {
        let descriptor = unsyncable();
        let strict = sync_directory_with(&descriptor, "sync", "note.md", false);
        assert!(strict.is_err(), "the strict policy still fails: {strict:?}");
        sync_directory_with(&descriptor, "sync", "note.md", true).unwrap();
    }
}
