use super::app_bundle_of;
use std::path::Path;

#[test]
fn a_bundled_binary_relaunches_its_bundle() {
    let executable = Path::new("/Applications/FUTO Notes.app/Contents/MacOS/futo-notes");
    assert_eq!(
        app_bundle_of(executable),
        Some(Path::new("/Applications/FUTO Notes.app"))
    );
    let uppercase = Path::new("/Applications/FUTO Notes.APP/Contents/MacOS/futo-notes");
    assert_eq!(
        app_bundle_of(uppercase),
        Some(Path::new("/Applications/FUTO Notes.APP"))
    );
}

#[test]
fn an_unbundled_binary_has_no_bundle() {
    assert_eq!(
        app_bundle_of(Path::new("/repo/target/debug/futo-notes")),
        None
    );
    assert_eq!(
        app_bundle_of(Path::new("/x/Contents/MacOS/futo-notes")),
        None
    );
}

#[cfg(target_os = "macos")]
mod macos {
    use crate::app_relaunch::{exec_after_exit, prepare_relaunch_pipe};
    use std::io::{Read, Write};
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    #[test]
    #[ignore = "subprocess for relaunch_outlives_notes_and_ignores_unrelated_children"]
    fn run_relaunch_pipe_owner() {
        prepare_relaunch_pipe();
        // This child stays alive on the outer test's stdin after this process exits.
        Command::new("/bin/cat")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the unrelated child");
        let home = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/relaunch-home");
        assert_eq!(
            std::fs::read_to_string(Path::new(home).join(".bashrc"))
                .expect("read relaunch fixture .bashrc"),
            "exit 0\n"
        );
        let mut helper = exec_after_exit(std::process::id())
            .unwrap()
            .args(["/usr/bin/printf", "[%s]", "a", "b c"])
            .env("SHELLOPTS", "noexec")
            .env("TMOUT", "1")
            .env("HOME", home)
            .env("SSH_CLIENT", "10.0.0.1 50000 22")
            .env_remove("SHLVL")
            .stdout(std::io::stderr())
            .spawn()
            .unwrap();
        // Past TMOUT's second plus the helper's sleep: a read that
        // timed out would have run the payload by now.
        std::thread::sleep(Duration::from_millis(2000));
        assert!(
            helper.try_wait().unwrap().is_none(),
            "relaunched before exit"
        );
    }

    #[test]
    fn relaunch_outlives_notes_and_ignores_unrelated_children() {
        let (mut payload, output) = UnixStream::pair().unwrap();
        payload
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut owner = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "app_relaunch::tests::macos::run_relaunch_pipe_owner",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(OwnedFd::from(output))
            .spawn()
            .unwrap();
        let mut unrelated_child_stdin = owner.stdin.take().unwrap();
        let mut bytes = [0; 8];
        payload
            .read_exact(&mut bytes)
            .expect("relaunch while the owner is unreaped");
        assert_eq!(&bytes, b"[a][b c]");
        assert!(owner.wait().unwrap().success());
        unrelated_child_stdin.write_all(b"still running\n").unwrap();
    }
}
