//! The picked-folder write check: the OS answers from permissions alone, so
//! asking leaves nothing behind.

use std::path::Path;

/// Refuses a picked folder this process may not create files in (crash #1788: a
/// vault owned by another user). The OS answers from permissions alone, so
/// nothing is written, and only a pick asks: a vault that refuses a write later
/// is caught by that write (`vault_fs::access_refused`).
pub(super) fn ensure_can_create_files_in(directory: &Path) -> Result<(), String> {
    can_create_files_in(directory).map_err(|error| {
        format!(
            "FUTO Notes can't create files in {}: {error}",
            crate::portal_vault::display_path(directory)
        )
    })
}

/// The kernel's access check: ownership, mode bits, ACLs, read-only mounts. Plain
/// `access`, not `faccessat(AT_EACCESS)`: glibc sends that as `faccessat2`, which
/// an old container's seccomp filter refuses for every folder.
#[cfg(unix)]
fn can_create_files_in(directory: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(directory.as_os_str().as_bytes())?;
    // SAFETY: `path` is a valid NUL-terminated string that outlives the call.
    if unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Opening the directory asking only for the right to add a file makes Windows
/// run its full access check at open time; the handle is closed immediately.
#[cfg(windows)]
fn can_create_files_in(directory: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_ADD_FILE: u32 = 0x0002;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    std::fs::OpenOptions::new()
        .access_mode(FILE_ADD_FILE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(directory)
        .map(drop)
}
