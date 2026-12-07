//! This device's secret store: the OS keyring, or a plain file in the app
//! data dir on a machine with no OS secret store at all (a Linux desktop
//! running no Secret Service, as on a bare Hyprland or i3 setup).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use super::file_storage::holds_no_secret;
use super::{HostedSlot, KeyringStore, SecretStore, KEYRING_REFUSED};

/// The fallback secrets file, relative to the app data dir. Its directory is
/// readable only by this user.
const FALLBACK_DIR: &str = ".sync-secrets";
const FALLBACK_FILE: &str = "secrets.json";
/// Held (an OS advisory lock) by whichever process is changing the secrets
/// file, so two launches of the app cannot overwrite each other's update. A
/// file of its own because every write replaces the secrets file itself.
const LOCK_FILE: &str = "secrets.lock";

/// The secrets file a machine with no OS secret store uses: one JSON object of
/// account → secret.
pub(super) struct FileStore {
    path: PathBuf,
}

/// Every `FileStore` read-modify-write holds this, so two secrets saved at
/// once cannot drop each other. [`LOCK_FILE`] does the same across processes.
static FILE_STORE_LOCK: Mutex<()> = Mutex::new(());

impl FileStore {
    /// Holds the cross-process lock until the returned handle drops. Taken for
    /// every read-modify-write, after the in-process mutex.
    fn lock_for_update(&self) -> Result<fs::File, String> {
        let dir = self.path.parent().ok_or("invalid sync secrets path")?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut options = fs::OpenOptions::new();
        options.create(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options
            .open(dir.join(LOCK_FILE))
            .map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        Ok(lock)
    }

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

    /// Whether the file holds a secret, as opposed to nothing or only
    /// non-secret entries ([`holds_no_secret`]: tombstones, the keyring marker,
    /// the hosted sign-in-fresh flag). A file that cannot be read counts as
    /// holding none.
    fn holds_secret(&self) -> bool {
        let _guard = FILE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
            .is_ok_and(|secrets| secrets.keys().any(|account| !holds_no_secret(account)))
    }
}

impl SecretStore for FileStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let _guard = FILE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.read()?.remove(account))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        let _guard = FILE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _process_lock = self.lock_for_update()?;
        let mut secrets = self.read()?;
        secrets.insert(account.to_owned(), secret.to_owned());
        self.write(&secrets)
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let _guard = FILE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !self.path.exists() {
            return Ok(());
        }
        let _process_lock = self.lock_for_update()?;
        let mut secrets = self.read()?;
        if secrets.remove(account).is_none() {
            return Ok(());
        }
        self.write(&secrets)
    }
}

/// Every `DeviceStore` access holds this. A read that moves a file secret into
/// the keyring and a delete are each several steps; without it a sign-out
/// landing between a read's steps would have the read put the token back. A
/// store is built per command, so the lock is process-wide.
static DEVICE_STORE_LOCK: Mutex<()> = Mutex::new(());

fn device_lock() -> std::sync::MutexGuard<'static, ()> {
    DEVICE_STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The file key that records "this account was deleted while the keyring
/// could not be reached". It holds no secret. A real account is an absolute
/// path or starts with a slot name, so none can spell it.
/// A tombstone's value when the file itself held what was deleted, so the
/// vault kept its secrets here; a delete only recorded for a keyring to replay
/// later is "1".
const HELD_IN_FILE: &str = "held";

fn deleted_while_away(account: &str) -> String {
    format!("~deleted|{account}")
}

/// The file key that records "an OS keyring has held this device's secrets".
/// Not a secret. With it present, a lookup the file cannot answer while the
/// keyring cannot be reached is an error, not "nothing there": the answer may
/// be in the keyring, and a caller that read "absent" would treat a vault it
/// holds as unclaimed.
const KEYRING_USED: &str = "~keyring-in-use";

/// For a hosted secret's account, the accounts whose presence in the fallback
/// file shows that its vault keeps its secrets there: the vault's own key and
/// its self-hosted password. `None` for any other account.
fn hosted_vault_evidence(account: &str) -> Option<[String; 2]> {
    let (prefix, rest) = account.split_once('|')?;
    HostedSlot::ALL
        .iter()
        .any(|slot| slot.prefix() == prefix)
        .then_some(())?;
    let (server, root) = rest.split_once('|')?;
    Some([
        HostedSlot::VaultKey.account(server, Path::new(root)),
        root.to_owned(),
    ])
}

/// This device's secret store: the OS keyring, or the [`FileStore`] when the
/// machine has no OS secret store at all.
///
/// `os_store_present` decides between "nothing to talk to" (use the file) and
/// "it refused" (report the error). A secret left in the file is moved into
/// the keyring the first time it is read with a working keyring, so a user who
/// starts a Secret Service later ends up with nothing on disk; being newer
/// than the keyring's copy of the same account, it replaces it. A delete clears
/// both, so a forgotten secret cannot come back from either: a delete made
/// while the keyring cannot be reached leaves a tombstone in the file, and the
/// next working keyring access drops its copy of that account first, so a
/// forgotten vault or a disconnected server's credentials do not return with
/// the service.
pub(super) struct DeviceStore<K, F> {
    keyring: K,
    file: F,
    os_store_present: fn() -> bool,
    /// Whether the vault these secrets belong to is connected to sync (holds
    /// a live checkpoint). Read only with no keyring to ask.
    vault_connected: VaultConnected,
}

/// [`DeviceStore::vault_connected`]'s answer, asked when needed.
pub(super) type VaultConnected = Box<dyn Fn() -> Result<bool, String> + Send + Sync>;

impl<K: SecretStore, F: SecretStore> DeviceStore<K, F> {
    /// Whether a keyring error means there is no OS secret store to ask. One
    /// that was reached and refused is not that, whatever the probe saw.
    fn no_os_store(&self, error: &str) -> bool {
        !error.starts_with(KEYRING_REFUSED) && !(self.os_store_present)()
    }

    /// Records, once, that the keyring answered: from then on its absence is
    /// an unknown, not an empty store. Required before a file copy is moved
    /// out, or a later launch with no keyring would read it as absent.
    fn record_keyring_reached(&self) -> Result<(), String> {
        if self.file.get(KEYRING_USED)?.is_none() {
            self.file.set(KEYRING_USED, "1")?;
        }
        Ok(())
    }

    /// [`Self::record_keyring_reached`], best effort.
    fn note_keyring_reached(&self) {
        let _ = self.record_keyring_reached();
    }

    /// What this device knows of `account` with no keyring to ask.
    fn get_without_keyring(&self, account: &str) -> Result<Option<String>, String> {
        if let Some(secret) = self.file.get(account)? {
            return Ok(Some(secret));
        }
        if self.file.get(&deleted_while_away(account))?.is_some() {
            return Ok(None);
        }
        if self.file.get(KEYRING_USED)?.is_some() || self.kept_in_a_keyring_before(account)? {
            return Err(
                "the OS secret store that holds this secret cannot be reached right now".to_owned(),
            );
        }
        Ok(None)
    }

    /// Whether `account`'s vault is connected but keeps none of its secrets in
    /// the file: an install that kept them in a keyring before this version,
    /// launched without one. Only this vault's own key or self-hosted password
    /// (or the tombstone a forget of it in the file left) shows the file is where it keeps
    /// them; a pending sign-in or another vault's secret does not, or a
    /// sign-in to another account would pass the account check. A connection
    /// that cannot be checked is an error.
    fn kept_in_a_keyring_before(&self, account: &str) -> Result<bool, String> {
        let Some(evidence) = hosted_vault_evidence(account) else {
            return Ok(false);
        };
        if !(self.vault_connected)()? {
            return Ok(false);
        }
        for kept in evidence {
            let forgotten = self.file.get(&deleted_while_away(&kept))?;
            if self.file.get(&kept)?.is_some() || forgotten.as_deref() == Some(HELD_IN_FILE) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Applies a tombstone left while the keyring was away: the keyring's copy
    /// of `account`, if it has one, is older than that delete, so it goes.
    /// Whether a tombstone was there.
    fn settle_tombstone(&self, account: &str, keyring_has_it: bool) -> Result<bool, String> {
        let tombstone = deleted_while_away(account);
        if self.file.get(&tombstone)?.is_none() {
            return Ok(false);
        }
        if keyring_has_it {
            self.keyring.delete(account)?;
        }
        self.file.delete(&tombstone)?;
        Ok(true)
    }
}

impl<K: SecretStore, F: SecretStore> SecretStore for DeviceStore<K, F> {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let _guard = device_lock();
        match self.keyring.get(account) {
            Ok(found) => {
                self.note_keyring_reached();
                let deleted_since = self.settle_tombstone(account, found.is_some())?;
                // A file copy was written while the keyring was away, so after
                // whatever the keyring holds (a keyring write removes the
                // file's copy): it wins, and replaces the keyring's.
                let Some(secret) = self.file.get(account)? else {
                    return Ok(if deleted_since { None } else { found });
                };
                // Best effort: if the move fails the file still has it.
                if self.keyring.set(account, &secret).is_ok()
                    && self.record_keyring_reached().is_ok()
                {
                    let _ = self.file.delete(account);
                }
                Ok(Some(secret))
            }
            Err(e) if self.no_os_store(&e) => self.get_without_keyring(account),
            Err(e) => Err(e),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        let _guard = device_lock();
        // A file copy wins every read with the keyring back, so `secret` must
        // never reach the keyring while an older one sits on disk: one left
        // there by a crash between the two writes would overrule it. Move the
        // file copy into the keyring and clear it first; stopping anywhere in
        // between leaves the two stores agreeing.
        if let Some(saved) = self.file.get(account)? {
            match self.keyring.set(account, &saved) {
                Ok(()) => {
                    self.record_keyring_reached()?;
                    self.file.delete(&deleted_while_away(account))?;
                    self.file.delete(account)?;
                }
                Err(e) if self.no_os_store(&e) => return self.file.set(account, secret),
                Err(e) => return Err(e),
            }
        }
        match self.keyring.set(account, secret) {
            Ok(()) => {
                self.note_keyring_reached();
                // A tombstone from before this write must not drop it.
                self.file.delete(&deleted_while_away(account))
            }
            Err(e) if self.no_os_store(&e) => self.file.set(account, secret),
            Err(e) => Err(e),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let _guard = device_lock();
        let keyring = match self.keyring.delete(account) {
            Ok(()) => {
                self.note_keyring_reached();
                self.file.delete(&deleted_while_away(account))
            }
            Err(e) if self.no_os_store(&e) => {
                // A repeated delete keeps the record that the file held it.
                let tombstone = deleted_while_away(account);
                let held = self.file.get(account)?.is_some()
                    || self.file.get(&tombstone)?.as_deref() == Some(HELD_IN_FILE);
                self.file
                    .set(&tombstone, if held { HELD_IN_FILE } else { "1" })
            }
            Err(e) => Err(e),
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
    let connection = match zbus::blocking::Connection::session() {
        Ok(connection) => connection,
        Err(error) => return !no_session_bus(&error),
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

/// Whether connecting to the session bus failed because there is none: no
/// socket where its address points, or nothing listening on it. Any other
/// failure (authentication, permissions, a transport error) leaves a bus and
/// its Secret Service possibly there, so it is not "no OS secret store".
#[cfg(target_os = "linux")]
fn no_session_bus(error: &zbus::Error) -> bool {
    // Only a failure to reach the address itself: zbus reports other I/O
    // (a nonce file a reachable bus wants read, say) as `InputOutput`.
    let zbus::Error::Connection(io, _) = error else {
        return false;
    };
    matches!(
        io.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
    )
}

/// Keychain and Credential Manager are part of the OS.
#[cfg(not(target_os = "linux"))]
fn os_secret_store_present() -> bool {
    true
}

impl<K: SecretStore> DeviceStore<K, FileStore> {
    /// Whether this device's sync secrets are in the fallback file right now:
    /// it holds one, and there is no OS secret store to move it into. Read for
    /// the Settings line that says so; never decides where a secret goes.
    pub(super) fn secrets_in_file(&self) -> bool {
        let _guard = device_lock();
        self.file.holds_secret() && !(self.os_store_present)()
    }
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

/// The directory the fallback file lives in, under `base` ([`data_dir`]).
pub(crate) fn secrets_dir(base: &Path) -> PathBuf {
    base.join(FALLBACK_DIR)
}

/// The store for this build, its fallback file under `base`.
fn device_store_at(base: &Path) -> DeviceSecretStore {
    with_vault_connected(base, Box::new(|| Ok(false)))
}

/// [`device_store_at`] for the hosted secrets of the vault at `root`, which
/// tell a device upgraded from a keyring from one that never had one.
pub(super) fn hosted_device_store_at(base: &Path, root: PathBuf) -> DeviceSecretStore {
    with_vault_connected(
        base,
        Box::new(move || {
            futo_notes_sync::has_live_checkpoint(&root)
                .map_err(|error| format!("cannot tell whether this vault is connected: {error}"))
        }),
    )
}

fn with_vault_connected(base: &Path, vault_connected: VaultConnected) -> DeviceSecretStore {
    DeviceStore {
        keyring: KeyringStore,
        file: FileStore {
            path: secrets_dir(base).join(FALLBACK_FILE),
        },
        os_store_present: os_secret_store_present,
        vault_connected,
    }
}

pub(super) fn device_store(app: &AppHandle) -> Result<DeviceSecretStore, String> {
    Ok(device_store_at(&data_dir(app)?))
}

#[cfg(test)]
mod tests;
