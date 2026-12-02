//! `open_regular_file`'s rules, held over both implementations like
//! `contract_tests.rs` (kept apart only for size): a file handed out by name
//! (an image the webview asks for) is a regular file inside the vault, read from
//! the handle that was checked (GH #65).

macro_rules! regular_file_contract {
    ($suite:ident, $implementation:ident) => {
        mod $suite {
            use crate::files::vault_fs::$implementation as vault_fs;

            #[test]
            fn a_regular_file_opens_and_reads_from_the_checked_handle() {
                use std::io::Read;
                let root = tempfile::tempdir().unwrap();
                std::fs::create_dir(root.path().join("trip")).unwrap();
                std::fs::write(root.path().join("trip/photo.png"), b"png").unwrap();
                let mut bytes = Vec::new();
                vault_fs::open_regular_file(root.path(), "trip/photo.png")
                    .unwrap()
                    .read_to_end(&mut bytes)
                    .unwrap();
                assert_eq!(bytes, b"png");
                assert!(vault_fs::open_regular_file(root.path(), "trip").is_err());
                assert!(vault_fs::open_regular_file(root.path(), "missing.png").is_err());
                assert!(vault_fs::open_regular_file(root.path(), "../photo.png").is_err());
            }

            #[cfg(unix)]
            #[test]
            fn a_symlink_out_of_the_vault_is_never_opened() {
                let outside = tempfile::tempdir().unwrap();
                std::fs::write(outside.path().join("secret.txt"), b"secret").unwrap();
                let root = tempfile::tempdir().unwrap();
                std::os::unix::fs::symlink(
                    outside.path().join("secret.txt"),
                    root.path().join("evil.png"),
                )
                .unwrap();
                std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).unwrap();
                std::fs::write(outside.path().join("inner.png"), b"png").unwrap();
                assert!(vault_fs::open_regular_file(root.path(), "evil.png").is_err());
                assert!(vault_fs::open_regular_file(root.path(), "linked/inner.png").is_err());
            }

            #[cfg(unix)]
            #[test]
            fn a_pipe_is_refused_without_waiting_for_a_writer() {
                let root = tempfile::tempdir().unwrap();
                let pipe = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(
                    root.path().join("pipe.png").as_os_str(),
                ))
                .unwrap();
                // SAFETY: `pipe` is a valid NUL-terminated path that outlives the call.
                let made = unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) };
                assert_eq!(made, 0, "mkfifo: {}", std::io::Error::last_os_error());
                assert!(vault_fs::open_regular_file(root.path(), "pipe.png").is_err());
            }
        }
    };
}

regular_file_contract!(shipped_implementation, platform);

#[cfg(unix)]
regular_file_contract!(portable_implementation, fallback);

/// Windows' filesystem boundary refuses a `:` in any component (a drive prefix,
/// an alternate data stream); Unix keeps it as an ordinary character. The Windows
/// rule is asserted in every build, by name, against the exact refusal. The Unix
/// rule is asserted only off Windows: a Windows host's own path parser reads a
/// leading `C:` as a drive prefix whatever the rule says.
#[test]
fn a_colon_component_is_refused_only_under_the_windows_rule() {
    use super::relative_components_on;
    for relative in [
        "C:evil.png",
        "sub/C:evil.png",
        "sub/photo.png:stream",
        "12:30.png",
    ] {
        assert_eq!(
            relative_components_on(relative, true),
            Err(format!("unsafe vault-relative path: {relative}")),
        );
        #[cfg(not(windows))]
        assert!(
            relative_components_on(relative, false).is_ok(),
            "{relative}"
        );
    }
    assert!(relative_components_on("sub/photo.png", true).is_ok());
}
