//! A keyring that goes away and comes back: what the file holds meanwhile,
//! and which copy wins when it returns.

use super::*;

/// A keyring that can be taken away and brought back, as a Secret Service
/// that is stopped for a while and started again.
pub(super) struct Switchable {
    entries: MemStore,
    up: std::sync::atomic::AtomicBool,
}

impl Switchable {
    pub(super) fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            entries: MemStore::default(),
            up: std::sync::atomic::AtomicBool::new(true),
        })
    }

    pub(super) fn set_up(&self, up: bool) {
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
    secrets.set_pending_recovery_key("{to-save}").unwrap();

    keyring.set_up(false);
    secrets.delete_vault_key().unwrap();
    secrets.delete_vault_account().unwrap();
    secrets.delete_session_token().unwrap();
    secrets.delete_pending_recovery_key().unwrap();

    keyring.set_up(true);
    assert_eq!(secrets.vault_key().unwrap(), None);
    assert_eq!(secrets.vault_account().unwrap(), None);
    assert_eq!(secrets.session_token().unwrap(), None);
    assert_eq!(secrets.pending_recovery_key().unwrap(), None);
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
                vault_connected: never_connected(),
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
        vault_connected: never_connected(),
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
fn a_secret_replaced_while_the_keyring_is_away_wins_when_it_returns() {
    // The storage refresh token rotates while the Secret Service is stopped:
    // the replacement lands in the file and the keyring keeps its
    // predecessor. When the service returns, the newer file copy is the one
    // read, and it replaces the keyring's.
    let keyring = Switchable::new();
    let store = device(keyring.clone(), absent);
    let account = account_for(Path::new("/vault")).unwrap();
    store.set(&account, "old").unwrap();

    keyring.set_up(false);
    store.set(&account, "new").unwrap();

    keyring.set_up(true);
    assert_eq!(store.get(&account).unwrap(), Some("new".to_owned()));
    assert_eq!(keyring.get(&account).unwrap(), Some("new".to_owned()));
    assert_eq!(store.file.get(&account).unwrap(), None);
}

/// A file whose deletes fail, as if the app died before clearing it.
struct UndeletableFile(MemStore);

impl SecretStore for UndeletableFile {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        self.0.get(account)
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.0.set(account, secret)
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Err("the app stopped here".to_owned())
    }
}

#[test]
fn a_keyring_write_never_lands_beside_an_older_file_copy() {
    // The file holds the token saved during an outage; the keyring is back
    // and the token rotates again. Had the new token reached the keyring with
    // the old one still on disk (the app dying before clearing it), the next
    // read would answer the old one and overwrite the new: so the file copy
    // is moved into the keyring and cleared first, and only then written.
    let account = account_for(Path::new("/vault")).unwrap();
    let file = UndeletableFile(MemStore::default());
    file.set(&account, "saved-while-away").unwrap();
    let store = DeviceStore {
        keyring: MemStore::default(),
        file,
        os_store_present: absent,
        vault_connected: never_connected(),
    };

    assert!(store.set(&account, "rotated").is_err());
    assert_eq!(
        store.keyring.get(&account).unwrap(),
        Some("saved-while-away".to_owned()),
        "the keyring holds the file's copy, never a newer one the file would overrule"
    );
    assert_eq!(
        store.get(&account).unwrap(),
        Some("saved-while-away".to_owned())
    );
}

/// A file that cannot record that a keyring answered.
struct MarkerRefusingFile(MemStore);

impl SecretStore for MarkerRefusingFile {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        self.0.get(account)
    }
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        if account == KEYRING_USED {
            return Err("disk full".to_owned());
        }
        self.0.set(account, secret)
    }
    fn delete(&self, account: &str) -> Result<(), String> {
        self.0.delete(account)
    }
}

#[test]
fn a_file_copy_stays_until_the_file_records_that_a_keyring_answered() {
    // A device that has only used the file meets a keyring for the first
    // time. If the file copy went before the file noted that a keyring now
    // holds secrets, a later launch with no keyring would read the account
    // as absent (a hosted vault as unclaimed) rather than out of reach.
    let account = account_for(Path::new("/vault")).unwrap();
    let saved = Some("saved-while-away".to_owned());
    let file_only_device = || {
        let keyring = Switchable::new();
        let file = MarkerRefusingFile(MemStore::default());
        file.set(&account, "saved-while-away").unwrap();
        let store = DeviceStore {
            keyring: keyring.clone(),
            file,
            os_store_present: absent,
            vault_connected: never_connected(),
        };
        (keyring, store)
    };

    // A write with the keyring back.
    let (keyring, store) = file_only_device();
    assert!(store.set(&account, "rotated").is_err());
    keyring.set_up(false);
    assert_eq!(store.get(&account), Ok(saved.clone()));

    // A read with the keyring back.
    let (keyring, store) = file_only_device();
    assert_eq!(store.get(&account), Ok(saved.clone()));
    keyring.set_up(false);
    assert_eq!(store.get(&account), Ok(saved));
}
