use super::*;
use crate::sync::password_store::qa_store::MemoryStore as MemStore;
use crate::sync::password_store::KEYRING_REFUSED;
use crate::sync::password_store::{
    account_for, delete_impl, get_impl, session_token_delete_impl, session_token_get_impl,
    session_token_set_impl, set_impl, KeyringVaultSecrets,
};
use futo_notes_sync::VaultSecrets as _;

/// A keyring that answers every call with an error, like the Secret
/// Service client on a bus with nothing behind it — or a locked one.
struct FailingStore;

impl SecretStore for FailingStore {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err("keyring refused".to_owned())
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Err("keyring refused".to_owned())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Err("keyring refused".to_owned())
    }
}

fn absent() -> bool {
    false
}

fn present() -> bool {
    true
}

fn device<K: SecretStore>(keyring: K, os_store_present: fn() -> bool) -> DeviceStore<K, MemStore> {
    DeviceStore {
        keyring,
        file: MemStore::default(),
        os_store_present,
    }
}

/// A keyring that can be taken away and brought back, as a Secret Service
/// that is stopped for a while and started again.
struct Switchable {
    entries: MemStore,
    up: std::sync::atomic::AtomicBool,
}

impl Switchable {
    fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            entries: MemStore::default(),
            up: std::sync::atomic::AtomicBool::new(true),
        })
    }

    fn set_up(&self, up: bool) {
        self.up.store(up, std::sync::atomic::Ordering::SeqCst);
    }

    fn reach(&self) -> Result<&MemStore, String> {
        if self.up.load(std::sync::atomic::Ordering::SeqCst) {
            Ok(&self.entries)
        } else {
            Err("no Secret Service on the session bus".to_owned())
        }
    }
}

impl SecretStore for Switchable {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        self.reach()?.get(account)
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.reach()?.set(account, secret)
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.reach()?.delete(account)
    }
}

/// Lets two `DeviceStore`s, as two commands on two threads build, share one
/// keyring and one file.
impl<T: SecretStore> SecretStore for std::sync::Arc<T> {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        (**self).get(account)
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        (**self).set(account, secret)
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        (**self).delete(account)
    }
}

#[test]
fn a_server_switch_made_while_the_keyring_is_away_does_not_bring_back_the_old_servers_credentials()
{
    // Connected to server A with a working keyring. The Secret Service is
    // stopped, the user disconnects and connects to server B (its password
    // lands in the file), and the service comes back: the keyring's copy
    // of A's credentials must not be read as B's.
    let keyring = Switchable::new();
    let store = device(keyring.clone(), absent);
    let root = Path::new("/vault");
    set_impl(&store, root, "server-a-password").unwrap();
    session_token_set_impl(&store, root, "server-a-token").unwrap();

    keyring.set_up(false);
    delete_impl(&store, root).unwrap();
    session_token_delete_impl(&store, root).unwrap();
    set_impl(&store, root, "server-b-password").unwrap();

    keyring.set_up(true);
    assert_eq!(
        get_impl(&store, root).unwrap(),
        Some("server-b-password".to_owned())
    );
    assert_eq!(session_token_get_impl(&store, root).unwrap(), None);
}

#[test]
fn a_forget_made_while_the_keyring_is_away_still_wins_when_it_returns() {
    let keyring = Switchable::new();
    let secrets = KeyringVaultSecrets {
        root: "/vault".into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(device(keyring.clone(), absent)),
    };
    secrets.set_vault_key(&[7u8; 32]).unwrap();
    secrets.set_vault_account("account-1").unwrap();
    secrets.set_session_token("hosted-session").unwrap();

    keyring.set_up(false);
    secrets.delete_vault_key().unwrap();
    secrets.delete_vault_account().unwrap();
    secrets.delete_session_token().unwrap();

    keyring.set_up(true);
    assert_eq!(secrets.vault_key().unwrap(), None);
    assert_eq!(secrets.vault_account().unwrap(), None);
    assert_eq!(secrets.session_token().unwrap(), None);
}

#[test]
fn a_hosted_vault_in_a_keyring_that_is_away_does_not_read_as_unclaimed() {
    // The vault key and its account live in the keyring. Launched with the
    // Secret Service not running, a lookup that reads "nothing here" would let
    // a sign-in to ANOTHER account pass the account check and upload this
    // vault's notes to it. It must be an error until the keyring is back.
    let keyring = Switchable::new();
    let secrets = KeyringVaultSecrets {
        root: "/vault".into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(device(keyring.clone(), absent)),
    };
    secrets.set_vault_key(&[7u8; 32]).unwrap();
    secrets.set_vault_account("account-1").unwrap();

    keyring.set_up(false);
    assert!(secrets.vault_key().is_err());
    assert!(secrets.vault_account().is_err());

    keyring.set_up(true);
    assert_eq!(
        secrets.vault_account().unwrap(),
        Some("account-1".to_owned())
    );
}

#[test]
fn a_secret_saved_while_the_keyring_is_away_reads_back_and_a_forgotten_one_reads_as_absent() {
    let keyring = Switchable::new();
    let store = device(keyring.clone(), absent);
    let root = Path::new("/vault");
    set_impl(&store, root, "first").unwrap();
    session_token_set_impl(&store, root, "token").unwrap();

    keyring.set_up(false);
    set_impl(&store, root, "typed-again").unwrap();
    assert_eq!(
        get_impl(&store, root).unwrap(),
        Some("typed-again".to_owned())
    );
    session_token_delete_impl(&store, root).unwrap();
    assert_eq!(session_token_get_impl(&store, root).unwrap(), None);
}

#[test]
fn with_no_os_secret_store_every_secret_survives_in_the_file() {
    // The reported bug: a Hyprland desktop with no Secret Service asked
    // for the sync password on every launch because nothing was kept.
    let store = device(FailingStore, absent);
    let root = Path::new("/vault");
    set_impl(&store, root, "hunter2").unwrap();
    session_token_set_impl(&store, root, "session-abc").unwrap();

    assert_eq!(get_impl(&store, root).unwrap(), Some("hunter2".to_owned()));
    assert_eq!(
        session_token_get_impl(&store, root).unwrap(),
        Some("session-abc".to_owned())
    );

    delete_impl(&store, root).unwrap();
    assert_eq!(get_impl(&store, root).unwrap(), None);
    assert_eq!(store.file.get(&account_for(root).unwrap()).unwrap(), None);
}

#[test]
fn with_no_os_secret_store_the_hosted_secrets_survive_in_the_file() {
    let secrets = KeyringVaultSecrets {
        root: "/vault".into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(device(FailingStore, absent)),
    };
    secrets.set_vault_key(&[7u8; 32]).unwrap();
    secrets.set_session_token("hosted-session").unwrap();
    assert_eq!(secrets.vault_key().unwrap(), Some([7u8; 32]));
    assert_eq!(
        secrets.session_token().unwrap(),
        Some("hosted-session".to_owned())
    );
    secrets.delete_vault_key().unwrap();
    assert_eq!(secrets.vault_key().unwrap(), None);
}

#[test]
fn a_secret_store_that_refuses_is_an_error_and_writes_nothing_to_disk() {
    // A locked keyring or a cancelled unlock prompt means the user HAS a
    // store; the secret must not quietly land in a file instead.
    let store = device(FailingStore, present);
    let root = Path::new("/vault");
    assert!(set_impl(&store, root, "hunter2").is_err());
    assert!(get_impl(&store, root).is_err());
    assert!(delete_impl(&store, root).is_err());
    assert_eq!(store.file.get(&account_for(root).unwrap()).unwrap(), None);
}

/// A file whose first read of a secret that is there pauses, running `window`
/// meanwhile: the gap in which another command can act mid-migration.
struct PausingFile {
    entries: MemStore,
    window: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl SecretStore for PausingFile {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let found = self.entries.get(account)?;
        if found.is_some() {
            let window = self.window.lock().unwrap().take();
            if let Some(window) = window {
                window();
            }
        }
        Ok(found)
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.entries.set(account, secret)
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.entries.delete(account)
    }
}

#[test]
fn a_sign_out_during_a_file_to_keyring_move_is_not_undone_by_it() {
    // A read finds the token in the file and is about to move it into the
    // keyring when a sign-out deletes it everywhere. The move must not put the
    // token back afterwards.
    use std::sync::Arc;
    let keyring = Arc::new(MemStore::default());
    let file = Arc::new(PausingFile {
        entries: MemStore::default(),
        window: std::sync::Mutex::new(None),
    });
    let account = account_for(Path::new("/vault")).unwrap();
    file.entries.set(&account, "refresh-token").unwrap();

    let sign_out = {
        let (keyring, file, account) = (keyring.clone(), file.clone(), account.clone());
        move || {
            let store = DeviceStore {
                keyring,
                file,
                os_store_present: present,
            };
            store.delete(&account).unwrap();
        }
    };
    let signing_out = Arc::new(std::sync::Mutex::new(None));
    *file.window.lock().unwrap() = Some(Box::new({
        let signing_out = signing_out.clone();
        move || {
            *signing_out.lock().unwrap() = Some(std::thread::spawn(sign_out));
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }));

    let reader = DeviceStore {
        keyring: keyring.clone(),
        file: file.clone(),
        os_store_present: present,
    };
    assert_eq!(
        reader.get(&account).unwrap(),
        Some("refresh-token".to_owned())
    );
    let signing_out = signing_out.lock().unwrap().take().unwrap();
    signing_out.join().unwrap();

    assert_eq!(keyring.get(&account).unwrap(), None);
    assert_eq!(file.entries.get(&account).unwrap(), None);
}

#[test]
fn a_keyring_that_was_reached_and_refused_is_never_a_reason_to_write_the_file() {
    // On an X11 session libdbus can autolaunch a bus and reach a Secret Service
    // that the session-bus probe cannot see, so the probe says "absent" while
    // the keyring answers with a refusal (a cancelled unlock prompt). That
    // refusal came from a store the user HAS.
    struct Refusing;
    impl SecretStore for Refusing {
        fn get(&self, _: &str) -> Result<Option<String>, String> {
            Err(format!("{KEYRING_REFUSED}prompt dismissed"))
        }
        fn set(&self, _: &str, _: &str) -> Result<(), String> {
            Err(format!("{KEYRING_REFUSED}prompt dismissed"))
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Err(format!("{KEYRING_REFUSED}prompt dismissed"))
        }
    }
    let store = device(Refusing, absent);
    let root = Path::new("/vault");
    assert!(set_impl(&store, root, "hunter2").is_err());
    assert!(get_impl(&store, root).is_err());
    assert!(delete_impl(&store, root).is_err());
    assert_eq!(store.file.get(&account_for(root).unwrap()).unwrap(), None);
}

#[test]
fn with_a_working_keyring_nothing_is_written_to_the_file() {
    let store = device(MemStore::default(), present);
    let root = Path::new("/vault");
    set_impl(&store, root, "hunter2").unwrap();
    assert_eq!(get_impl(&store, root).unwrap(), Some("hunter2".to_owned()));
    assert_eq!(store.file.get(&account_for(root).unwrap()).unwrap(), None);
}

#[test]
fn a_file_secret_moves_into_a_keyring_that_appears_later() {
    // The user starts a Secret Service after running without one: the
    // password must survive, and stop sitting on disk.
    let store = device(MemStore::default(), present);
    let account = account_for(Path::new("/vault")).unwrap();
    store.file.set(&account, "hunter2").unwrap();

    assert_eq!(store.get(&account).unwrap(), Some("hunter2".to_owned()));
    assert_eq!(
        store.keyring.get(&account).unwrap(),
        Some("hunter2".to_owned())
    );
    assert_eq!(store.file.get(&account).unwrap(), None);
}

#[test]
fn saving_to_the_keyring_drops_an_older_file_copy() {
    let store = device(MemStore::default(), present);
    let account = account_for(Path::new("/vault")).unwrap();
    store.file.set(&account, "old").unwrap();
    store.set(&account, "new").unwrap();
    assert_eq!(store.file.get(&account).unwrap(), None);
    assert_eq!(store.get(&account).unwrap(), Some("new".to_owned()));
}

#[test]
fn a_delete_clears_the_keyring_and_the_file() {
    // Forget / disconnect / Full reset must leave nothing to resurface.
    let store = device(MemStore::default(), present);
    let account = account_for(Path::new("/vault")).unwrap();
    store.keyring.set(&account, "in-keyring").unwrap();
    store.file.set(&account, "on-disk").unwrap();
    store.delete(&account).unwrap();
    assert_eq!(store.keyring.get(&account).unwrap(), None);
    assert_eq!(store.file.get(&account).unwrap(), None);
}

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

// The probe against a real session bus. `#[ignore]` because the answer
// depends on the machine; run it by hand both ways:
//   cargo test -p futo-notes-tauri --lib -- --ignored secret_store_probe
//   dbus-run-session --config-file=<bus with no services> -- <test binary> --ignored secret_store_probe
// and compare with `busctl --user status org.freedesktop.secrets`.
#[test]
#[ignore = "depends on this machine's session bus"]
#[allow(clippy::print_stdout)] // Its whole output is this line, read by hand.
fn secret_store_probe_reports_this_session() {
    println!("os_secret_store_present = {}", os_secret_store_present());
}
