//! This device's secret store: the OS keyring, or a plain file in the app
//! data dir on a machine with no OS secret store at all (a Linux desktop
//! running no Secret Service, as on a bare Hyprland or i3 setup).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use super::{KeyringStore, SecretStore};

/// The fallback secrets file, relative to the app data dir. Its directory is
/// readable only by this user.
const FALLBACK_DIR: &str = "sync-secrets";
const FALLBACK_FILE: &str = "secrets.json";

/// The secrets file a machine with no OS secret store uses: one JSON object of
/// account → secret.
pub(super) struct FileStore {
    path: PathBuf,
}

/// Every `FileStore` read-modify-write holds this, so two secrets saved at
/// once cannot drop each other.
static FILE_STORE_LOCK: Mutex<()> = Mutex::new(());

impl FileStore {
    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| format!("sync secrets file is unreadable: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn write(&self, secrets: &BTreeMap<String, String>) -> Result<(), String> {
        if secrets.is_empty() {
            return match fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let dir = self.path.parent().ok_or("invalid sync secrets path")?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        // The file itself is written owner-only; the directory is tightened
        // too, on every write, in case it was created looser.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string(secrets).map_err(|e| e.to_string())?;
        futo_notes_core::files::write_atomic_private_text(&self.path, &json)
    }
}

impl SecretStore for FileStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let _guard = FILE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.read()?.remove(account))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        let _guard = FILE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut secrets = self.read()?;
        secrets.insert(account.to_owned(), secret.to_owned());
        self.write(&secrets)
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let _guard = FILE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut secrets = self.read()?;
        if secrets.remove(account).is_none() {
            return Ok(());
        }
        self.write(&secrets)
    }
}

/// This device's secret store: the OS keyring, or the [`FileStore`] when the
/// machine has no OS secret store at all.
///
/// `os_store_present` decides between "nothing to talk to" (use the file) and
/// "it refused" (report the error). A secret left in the file is moved into
/// the keyring the first time it is read with a working keyring, so a user who
/// starts a Secret Service later ends up with nothing on disk. A delete clears
/// both, so a forgotten secret cannot come back from either.
pub(super) struct DeviceStore<K, F> {
    keyring: K,
    file: F,
    os_store_present: fn() -> bool,
}

impl<K: SecretStore, F: SecretStore> SecretStore for DeviceStore<K, F> {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        match self.keyring.get(account) {
            Ok(Some(secret)) => Ok(Some(secret)),
            Ok(None) => {
                let Some(secret) = self.file.get(account)? else {
                    return Ok(None);
                };
                // Best effort: if the move fails the file still has it.
                if self.keyring.set(account, &secret).is_ok() {
                    let _ = self.file.delete(account);
                }
                Ok(Some(secret))
            }
            Err(_) if !(self.os_store_present)() => self.file.get(account),
            Err(e) => Err(e),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        match self.keyring.set(account, secret) {
            Ok(()) => {
                // The keyring copy wins every read; this only stops an older
                // value lingering on disk.
                let _ = self.file.delete(account);
                Ok(())
            }
            Err(_) if !(self.os_store_present)() => self.file.set(account, secret),
            Err(e) => Err(e),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let keyring = match self.keyring.delete(account) {
            Err(_) if !(self.os_store_present)() => Ok(()),
            other => other,
        };
        let file = self.file.delete(account);
        keyring.and(file)
    }
}

/// Whether this machine has an OS secret store to ask, as opposed to one that
/// is there and refusing. Only a definite "no Secret Service on the session
/// bus, and none it can start" — or no session bus at all — answers false; a
/// probe that cannot tell answers true, so the keyring's own error stands.
#[cfg(target_os = "linux")]
fn os_secret_store_present() -> bool {
    const SECRET_SERVICE: &str = "org.freedesktop.secrets";
    let Ok(connection) = zbus::blocking::Connection::session() else {
        return false;
    };
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&connection) else {
        return true;
    };
    let Ok(name) = zbus::names::BusName::try_from(SECRET_SERVICE) else {
        return true;
    };
    if dbus.name_has_owner(name).unwrap_or(true) {
        return true;
    }
    dbus.list_activatable_names().map_or(true, |names| {
        names
            .iter()
            .any(|activatable| activatable.as_str() == SECRET_SERVICE)
    })
}

/// Keychain and Credential Manager are part of the OS.
#[cfg(not(target_os = "linux"))]
fn os_secret_store_present() -> bool {
    true
}

pub(super) type DeviceSecretStore = DeviceStore<KeyringStore, FileStore>;

/// The directory the fallback file lives under: the app data dir, so the
/// dev/prod split (M3) comes from the bundle identifier, and
/// `FUTO_NOTES_DATA_DIR` still wins so a worktree dev run keeps its own.
pub(crate) fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    crate::vault_location::environment_data_dir().map_or_else(
        || app.path().app_data_dir().map_err(|error| error.to_string()),
        Ok,
    )
}

/// The store for this build, its fallback file under `base`.
pub(super) fn device_store_at(base: &Path) -> DeviceSecretStore {
    DeviceStore {
        keyring: KeyringStore,
        file: FileStore {
            path: base.join(FALLBACK_DIR).join(FALLBACK_FILE),
        },
        os_store_present: os_secret_store_present,
    }
}

pub(super) fn device_store(app: &AppHandle) -> Result<DeviceSecretStore, String> {
    Ok(device_store_at(&data_dir(app)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::password_store::qa_store::MemoryStore as MemStore;
    use crate::sync::password_store::{
        account_for, delete_impl, get_impl, session_token_get_impl, session_token_set_impl,
        set_impl, KeyringVaultSecrets,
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

    fn device<K: SecretStore>(
        keyring: K,
        os_store_present: fn() -> bool,
    ) -> DeviceStore<K, MemStore> {
        DeviceStore {
            keyring,
            file: MemStore::default(),
            os_store_present,
        }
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
    fn secret_store_probe_reports_this_session() {
        println!("os_secret_store_present = {}", os_secret_store_present());
    }
}
