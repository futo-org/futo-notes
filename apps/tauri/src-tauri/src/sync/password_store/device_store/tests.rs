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

/// A vault with no live sync checkpoint.
fn never_connected() -> VaultConnected {
    Box::new(|| Ok(false))
}

fn device<K: SecretStore>(keyring: K, os_store_present: fn() -> bool) -> DeviceStore<K, MemStore> {
    DeviceStore {
        keyring,
        file: MemStore::default(),
        os_store_present,
        vault_connected: never_connected(),
    }
}

mod file_store;
mod keyring_away;
mod upgrade;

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
fn with_no_os_secret_store_a_recovery_key_to_save_survives_until_confirmed() {
    // Creating a vault writes the recovery key to save before the server
    // holds the vault and before the vault key is kept; with no Secret
    // Service it must still come back at the next launch, and confirming it
    // must leave nothing behind in the file.
    let secrets = KeyringVaultSecrets {
        root: "/vault".into(),
        server: "https://hosted.example".to_owned(),
        store: Box::new(device(FailingStore, absent)),
    };
    secrets.set_pending_recovery_key("{to-save}").unwrap();
    assert_eq!(
        secrets.pending_recovery_key().unwrap().as_deref(),
        Some("{to-save}")
    );
    secrets.set_vault_key(&[7u8; 32]).unwrap();

    secrets.delete_pending_recovery_key().unwrap();
    assert_eq!(secrets.pending_recovery_key().unwrap(), None);
    assert_eq!(secrets.vault_key().unwrap(), Some([7u8; 32]));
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

#[cfg(target_os = "linux")]
#[test]
fn only_a_missing_session_bus_counts_as_no_os_secret_store() {
    // A session bus that cannot be connected to for any other reason may
    // still have a Secret Service behind it: that must never send a secret
    // to the plain file.
    use std::io::{Error, ErrorKind};
    use std::sync::Arc;
    let io = |kind: ErrorKind| zbus::Error::InputOutput(Arc::new(Error::from(kind)));
    // What `Connection::session()` returns for a socket that is not there.
    let connect = |kind: ErrorKind| {
        let address: zbus::Address = "unix:path=/nonexistent/bus".parse().unwrap();
        zbus::Error::Connection(Arc::new(Error::from(kind)), address)
    };
    assert!(no_session_bus(&connect(ErrorKind::NotFound)));
    assert!(no_session_bus(&connect(ErrorKind::ConnectionRefused)));
    assert!(!no_session_bus(&connect(ErrorKind::PermissionDenied)));
    // The same error kind after the bus answered (zbus reading a nonce file
    // the bus asked for) is not a missing bus.
    assert!(!no_session_bus(&io(ErrorKind::NotFound)));
    assert!(!no_session_bus(&io(ErrorKind::ConnectionRefused)));
    assert!(!no_session_bus(&io(ErrorKind::PermissionDenied)));
    assert!(!no_session_bus(&zbus::Error::Handshake(
        "authentication failed".to_owned()
    )));
    assert!(!no_session_bus(&zbus::Error::Address("garbled".to_owned())));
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
