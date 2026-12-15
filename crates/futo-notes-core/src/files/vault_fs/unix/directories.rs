//! Existence, mtimes, parent fsync, and directory create, remove, and clear.

use std::ffi::{CStr, OsStr};
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{
    futimens, mkdirat, openat, unlinkat, AtFlags, FileType, Mode, OFlags, Timespec, Timestamps,
    UTIME_OMIT,
};

use super::{
    entry_type, open_directory, open_parent, open_root, reject_symlink, report_local_sync,
    sync_directory, sync_directory_with,
};
use crate::files::vault_fs::{
    cleared, context, entry_path, in_root, note_create_failure, refused_create, writable,
    OpenParentError,
};

pub(in crate::files::vault_fs) fn exists(root: &Path, relative: &str) -> Result<bool, String> {
    let parent = match open_parent(root, relative, false) {
        Ok(parent) => parent,
        Err(OpenParentError::NotFound(_)) => return Ok(false),
        Err(error) => return Err(error.message()),
    };
    reject_symlink(&parent, "inspect", relative)?;
    match entry_type(&parent.directory, &parent.leaf) {
        Ok(_) => Ok(true),
        Err(rustix::io::Errno::NOENT) => {
            sync_directory(
                &parent.directory,
                "sync directory before trusting absent path",
                relative,
            )?;
            Ok(false)
        }
        Err(error) => Err(context("inspect", relative, error)),
    }
}

pub(in crate::files::vault_fs) fn set_mtime_ms(
    root: &Path,
    relative: &str,
    modified_at_ms: i64,
) -> Result<(), String> {
    let parent = open_parent(root, relative, false).map_err(OpenParentError::message)?;
    let file = openat(
        &parent.directory,
        &parent.leaf,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| context("open for timestamp update", relative, error))?;
    let milliseconds = modified_at_ms.max(0);
    futimens(
        &file,
        &Timestamps {
            last_access: Timespec {
                tv_sec: 0,
                tv_nsec: UTIME_OMIT,
            },
            last_modification: Timespec {
                tv_sec: milliseconds / 1000,
                tv_nsec: ((milliseconds % 1000) * 1_000_000) as _,
            },
        },
    )
    .map_err(|error| context("update timestamp for", relative, error))
}

pub(in crate::files::vault_fs) fn sync_parent(root: &Path, relative: &str) -> Result<(), String> {
    let parent = open_parent(root, relative, false).map_err(OpenParentError::message)?;
    sync_directory(
        &parent.directory,
        "sync directory before adopting existing content",
        relative,
    )
}

/// `sync_parent` under the local-store policy: a filesystem with no directory
/// fsync is tolerated, any other failure is not.
pub(in crate::files::vault_fs) fn sync_parent_local(
    root: &Path,
    relative: &str,
) -> Result<(), String> {
    let parent = open_parent(root, relative, false).map_err(OpenParentError::message)?;
    sync_directory_with(
        &parent.directory,
        "sync directory before acknowledging a saved note",
        relative,
        true,
    )
}

pub(in crate::files::vault_fs) fn create_dir(root: &Path, relative: &str) -> Result<(), String> {
    let parent = open_parent(root, relative, false).map_err(OpenParentError::message)?;
    refused_create(rustix::io::Errno::ACCESS)
        .and_then(|()| mkdirat(&parent.directory, &parent.leaf, Mode::from_raw_mode(0o755)))
        .map_err(|e| {
            note_create_failure(&e.into(), in_root(relative));
            context("create directory", relative, e)
        })?;
    report_local_sync(sync_directory(
        &parent.directory,
        "sync created directory",
        relative,
    ));
    Ok(())
}

pub(in crate::files::vault_fs) fn remove_dir(
    root: &Path,
    relative: &str,
    recursive: bool,
) -> Result<(), String> {
    let parent = open_parent(root, relative, false).map_err(OpenParentError::message)?;
    if recursive {
        let directory = open_directory(&parent.directory, &parent.leaf)
            .map_err(|e| context("open directory for removal", relative, e))?;
        empty_directory(&directory)?;
    }
    unlinkat(&parent.directory, &parent.leaf, AtFlags::REMOVEDIR)
        .map_err(|e| context("remove directory", relative, e))?;
    report_local_sync(sync_directory(
        &parent.directory,
        "sync removed directory",
        relative,
    ));
    Ok(())
}

fn empty_directory(directory: &OwnedFd) -> Result<(), String> {
    let entries = rustix::fs::Dir::read_from(directory).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if is_dot_entry(name) {
            continue;
        }
        // Re-open directories no-follow; a raced link is never traversed.
        let metadata = entry_type(directory, name).map_err(|e| e.to_string())?;
        if metadata == FileType::Directory {
            let child = open_child_directory(directory, name).map_err(|e| e.to_string())?;
            empty_directory(&child)?;
            unlinkat(directory, name, AtFlags::REMOVEDIR).map_err(|e| e.to_string())?;
        } else {
            unlinkat(directory, name, AtFlags::empty()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn is_dot_entry(name: &CStr) -> bool {
    name.to_bytes() == b"." || name.to_bytes() == b".."
}

fn open_child_directory(directory: &OwnedFd, name: &CStr) -> rustix::io::Result<OwnedFd> {
    use std::os::unix::ffi::OsStrExt;
    open_directory(directory, OsStr::from_bytes(name.to_bytes()))
}

pub(in crate::files::vault_fs) fn clear(root: &Path) -> Result<(), String> {
    let directory = open_root(root).map_err(OpenParentError::message)?;
    let mut failures = Vec::new();
    clear_directory(root, &directory, "", &mut failures);
    report_local_sync(sync_directory(&directory, "sync cleared vault", "."));
    cleared(failures)
}

/// Removes every entry of `directory`, the vault folder `folder`, that it can.
/// Returns whether it removed them all; what it kept is in `failures`.
fn clear_directory(
    root: &Path,
    directory: &OwnedFd,
    folder: &str,
    failures: &mut Vec<String>,
) -> bool {
    let entries = match rustix::fs::Dir::read_from(directory) {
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
        let name = entry.file_name();
        if is_dot_entry(name) {
            continue;
        }
        let relative = entry_path(folder, &name.to_string_lossy());
        emptied &= clear_entry(root, directory, name, &relative, failures);
    }
    emptied
}

/// Removes `name`, the vault path `relative`, from `directory`: a folder after
/// everything in it, and not at all once it keeps an entry. Returns whether it
/// is gone; what kept it is in `failures`.
fn clear_entry(
    root: &Path,
    directory: &OwnedFd,
    name: &CStr,
    relative: &str,
    failures: &mut Vec<String>,
) -> bool {
    // Re-open directories no-follow; a raced link is never traversed.
    let removed = entry_type(directory, name)
        .map_err(|e| context("remove", relative, e))
        .and_then(|kind| {
            let flags = if kind == FileType::Directory {
                let child = open_child_directory(directory, name)
                    .map_err(|e| context("open directory for removal", relative, e))?;
                if !clear_directory(root, &child, relative, failures) {
                    return Ok(false);
                }
                AtFlags::REMOVEDIR
            } else {
                AtFlags::empty()
            };
            writable(root, "remove", &[relative])?;
            unlinkat(directory, name, flags).map_err(|e| context("remove", relative, e))?;
            Ok(true)
        });
    removed.unwrap_or_else(|error| {
        failures.push(error);
        false
    })
}
