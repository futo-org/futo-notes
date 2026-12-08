//! The AppImage's launcher points `LD_LIBRARY_PATH` into the AppImage, and a host program the app
//! starts then loads the AppImage's older libraries and can crash (xdg-mime's `cut` on Ubuntu
//! 26.04). glibc reads it only as a process starts, so dropping it reaches only those programs.
//! WebKit's helpers get it back from the launchers scripts/patch-appimage.mjs puts in front of
//! them.

use std::ffi::{OsStr, OsString};
use std::path::Path;

/// The user's own entries. The launcher puts the AppImage's first and ends with an empty entry
/// (the working directory) when the user set none.
fn library_path_outside_appimage(library_path: &OsStr, appdir: &Path) -> Option<OsString> {
    let user_entries: Vec<_> = std::env::split_paths(library_path)
        .filter(|entry| !entry.as_os_str().is_empty() && !entry.starts_with(appdir))
        .collect();
    if user_entries.is_empty() {
        return None;
    }
    std::env::join_paths(user_entries).ok()
}

pub(crate) fn drop_appimage_library_path() {
    let (Some(appdir), Some(library_path)) = (
        std::env::var_os("APPDIR"),
        std::env::var_os("LD_LIBRARY_PATH"),
    ) else {
        return;
    };
    match library_path_outside_appimage(&library_path, Path::new(&appdir)) {
        Some(user_library_path) => std::env::set_var("LD_LIBRARY_PATH", user_library_path),
        None => std::env::remove_var("LD_LIBRARY_PATH"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_users_entries() {
        let appdir = Path::new("/tmp/.mount_FUTO-a1");
        let launcher = "/tmp/.mount_FUTO-a1/usr/lib/:/tmp/.mount_FUTO-a1/usr/lib64/:";
        let cases: [(String, Option<&str>); 3] = [
            (launcher.to_owned(), None),
            (
                format!("{launcher}/opt/tool/lib:/usr/local/lib"),
                Some("/opt/tool/lib:/usr/local/lib"),
            ),
            (
                format!("{launcher}/tmp/.mount_FUTO-a10/usr/lib"),
                Some("/tmp/.mount_FUTO-a10/usr/lib"),
            ),
        ];
        for (library_path, expected) in cases {
            assert_eq!(
                library_path_outside_appimage(OsStr::new(&library_path), appdir),
                expected.map(OsString::from),
                "{library_path}"
            );
        }
    }
}
