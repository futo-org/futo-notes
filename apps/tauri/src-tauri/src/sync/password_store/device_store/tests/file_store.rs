//! The fallback secrets file itself: its accounts, its lock, its modes.

use super::*;

fn temp_secrets_path() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir()
        .join(format!(
            "futo-notes-secrets-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
        .join(FALLBACK_DIR)
        .join(FALLBACK_FILE)
}

#[test]
fn the_file_store_keeps_accounts_apart_and_removes_the_file_when_empty() {
    let path = temp_secrets_path();
    let store = FileStore { path: path.clone() };
    store.set("/dev-vault", "dev-pw").unwrap();
    store.set("/prod-vault", "prod-pw").unwrap();
    // A second store over the same file stands in for the next launch.
    let relaunched = FileStore { path: path.clone() };
    assert_eq!(
        relaunched.get("/dev-vault").unwrap(),
        Some("dev-pw".to_owned())
    );
    assert_eq!(
        relaunched.get("/prod-vault").unwrap(),
        Some("prod-pw".to_owned())
    );

    relaunched.delete("/dev-vault").unwrap();
    assert_eq!(relaunched.get("/dev-vault").unwrap(), None);
    assert_eq!(
        relaunched.get("/prod-vault").unwrap(),
        Some("prod-pw".to_owned())
    );
    relaunched.delete("/prod-vault").unwrap();
    assert!(!path.exists(), "an empty store leaves no file behind");
    relaunched.delete("/prod-vault").unwrap();

    let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
}

#[test]
fn settings_reports_the_file_only_while_it_holds_a_secret_and_no_keyring_runs() {
    let path = temp_secrets_path();
    let store = |os_store_present| DeviceStore {
        keyring: FailingStore,
        file: FileStore { path: path.clone() },
        os_store_present,
        vault_connected: never_connected(),
    };
    let account = account_for(Path::new("/vault")).unwrap();
    assert!(!store(absent).secrets_in_file(), "nothing saved yet");

    store(absent).set(&account, "hunter2").unwrap();
    assert!(store(absent).secrets_in_file());
    // A Secret Service has appeared: the next read moves the secret off disk,
    // and "no system keyring is running" is no longer true.
    assert!(!store(present).secrets_in_file());

    // Forgotten: only the non-secret tombstone is left in the file.
    store(absent).delete(&account).unwrap();
    assert!(path.exists(), "the tombstone keeps the file");
    assert!(!store(absent).secrets_in_file());

    // A hosted sign-out leaves its non-secret "sign in fresh" flag behind.
    store(absent)
        .set("sign-in-fresh|https://notes.example|/vault", "1")
        .unwrap();
    assert!(!store(absent).secrets_in_file());

    let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
}

#[test]
fn a_second_process_changing_the_file_waits_for_the_first() {
    // With no session bus the single-instance plugin cannot see an earlier
    // launch, so two processes can update the same file. The in-process mutex
    // does not reach the other one; an OS file lock does. Taking the lock from
    // a second handle stands in for the other process.
    let path = temp_secrets_path();
    let dir = path.parent().unwrap().to_owned();
    fs::create_dir_all(&dir).unwrap();
    let other_process = fs::File::create(dir.join(LOCK_FILE)).unwrap();
    other_process.lock().unwrap();

    let (done, finished) = std::sync::mpsc::channel();
    let writer_path = path.clone();
    let writer = std::thread::spawn(move || {
        FileStore { path: writer_path }
            .set("/vault", "hunter2")
            .unwrap();
        done.send(()).unwrap();
    });
    assert!(
        finished
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err(),
        "a write went through while another process held the lock"
    );
    other_process.unlock().unwrap();
    finished
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the write proceeds once the lock is free");
    writer.join().unwrap();
    assert_eq!(
        FileStore { path: path.clone() }.get("/vault").unwrap(),
        Some("hunter2".to_owned())
    );
    let _ = fs::remove_dir_all(dir.parent().unwrap());
}

#[cfg(unix)]
#[test]
fn only_this_user_can_open_the_secrets_directory() {
    use std::os::unix::fs::PermissionsExt;
    let path = temp_secrets_path();
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();

    FileStore { path: path.clone() }
        .set("/vault", "hunter2")
        .unwrap();
    let mode = fs::metadata(dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700, "a looser pre-existing directory is tightened");

    let _ = fs::remove_dir_all(dir.parent().unwrap());
}

#[cfg(unix)]
#[test]
fn only_this_user_can_read_the_secrets_file() {
    use std::os::unix::fs::PermissionsExt;
    let mode_of = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let path = temp_secrets_path();
    let store = FileStore { path: path.clone() };

    store.set("/vault", "hunter2").unwrap();
    assert_eq!(mode_of(&path), 0o600, "a new secrets file is owner-only");
    store.set("/vault", "changed").unwrap();
    assert_eq!(mode_of(&path), 0o600, "an overwrite stays owner-only");

    // A file an older build left world-readable is replaced by a private one.
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    store.set("/other", "pw").unwrap();
    assert_eq!(mode_of(&path), 0o600, "a looser existing file is tightened");

    let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
}
