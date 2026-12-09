//! OS-keyring-backed storage for this device's E2EE sync secrets: the
//! self-hosted vault password and session token, and the hosted secrets
//! ([`KeyringVaultSecrets`]), among them a recovery key waiting to be
//! confirmed saved.
//!
//! The vault password used to live in plaintext inside `.app-state.json`
//! under the notes root (F6), so any vault backup / Syncthing / Dropbox /
//! `git init` of the notes directory leaked it. It now lives in the OS
//! secret store — Secret Service on Linux, Keychain on macOS, Credential
//! Manager on Windows — mirroring the native shells (iOS Keychain / Android
//! Keystore).
//!
//! A machine with no OS secret store at all — a Linux desktop running no
//! Secret Service, as on a bare Hyprland or i3 setup — keeps the secrets in a
//! plain file in the app data dir instead ([`device_store`]), never in the vault,
//! so a sync password survives a restart everywhere. That file is not
//! encrypted: with no secret store there is nowhere to keep an encryption key,
//! so encrypting it would only obscure it. A store that exists but refuses (a
//! locked keyring, a cancelled unlock prompt) is still an error, never a reason
//! to write to disk.
//!
//! Every secret is scoped per vault: the keyring *account* is built from the
//! canonical notes-root path, so the debug (`fake-notes`) and production
//! (`futo-notes`) vaults — and any `FUTO_NOTES_DATA_DIR` worktree — keep
//! independent entries, exactly like the old per-`.app-state.json` scoping.
//! The password's account is the bare path and stays that way, so entries
//! written by earlier versions keep resolving; every other secret prefixes it
//! with its slot.
//!
//! **Hosted secrets never reach the webview** (ADR 0014, decision 5; plan M3).
//! [`KeyringVaultSecrets`] hands them to the engine's `VaultSecrets` port and
//! nothing else reads them: no command returns one. That is also why the hosted
//! session token has a slot of its own (`hosted-session:`) rather than sharing
//! `session-token:`, which `e2ee_session_token_get` returns to the self-hosted
//! flow in the webview.
//!
//! **Hosted secrets belong to a server as well as a vault.** Each hosted entry's
//! account names the hosted server it was issued by, so a setup pointed at any
//! other address — a webview that passed one, a debug override — finds nothing
//! to send there. A secret is only ever read back by the server that minted it.
//!
//! **Every account needs an absolute notes root.** The password's account is the
//! bare root, so a relative "root" spelled like a hosted entry's account would
//! otherwise read that entry back through `e2ee_password_get`.
//!
//! **Writes overwrite in place.** The storage refresh token rotates on every
//! exchange and the engine writes the replacement before it uses the access
//! token that came with it, so a write must never be a delete then an add: a
//! crash between the two would leave no token at all. `keyring`'s
//! `set_password` replaces an existing entry in place on all three backends —
//! the Keychain item is updated (macOS), the unique matching Secret Service
//! item is updated or created with `replace` (Linux), `CredWriteW` replaces the
//! credential (Windows) — and returns once the store has it.
//!
//! **A debug build can keep every secret in memory instead.** Started with
//! `FUTO_QA_EPHEMERAL_SECRETS=1`, it uses `qa_store` for this process alone,
//! and a write there marks the vault's keyring entries stale so the next
//! keyring-backed process deletes them first (`stale_keyring`). Release builds
//! compile neither in.
//!
//! A document-portal vault's path contains a document id. Re-picking the same
//! folder returns the SAME id while its entry exists (`REUSE_EXISTING`), so an
//! ordinary re-pick keeps the saved password; a folder re-picked after its entry
//! was REVOKED comes back under a new id, orphaning the account, and sync asks
//! once more. Deliberate: the new path cannot prove "same vault", a wrong guess
//! would hand one vault's password to another, and the cost is one re-prompt
//! after an explicit revocation — with the M3 dev/prod split intact.

use std::path::Path;

use tauri::AppHandle;

use crate::background_tasks::blocking;

// Not compiled into release builds (tests excepted, for the fake store).
mod device_store;
pub(crate) mod file_storage;
mod hosted_secrets;
#[cfg(any(debug_assertions, test))]
mod qa_store;
mod stale_keyring;

pub(crate) use device_store::{data_dir, secrets_dir};
use device_store::{device_store, hosted_device_store_at, DeviceSecretStore};
pub(crate) use hosted_secrets::KeyringVaultSecrets;
use stale_keyring::resolve_store;

const KEYRING_SERVICE: &str = "FUTO Notes E2EE sync";

/// Abstracts the OS secret store so the command logic is testable without a
/// live Secret Service / Keychain (see the `#[cfg(test)]` module).
trait SecretStore {
    /// `Ok(None)` — not an error — when no entry exists for `account`.
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    /// Idempotent: deleting a missing entry succeeds.
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// Starts the error of a keyring that was reached and said no — a locked
/// collection, a dismissed unlock prompt. The device store never answers such
/// an error by writing a file: the user HAS a secret store, whatever a probe of
/// the session bus saw.
const KEYRING_REFUSED: &str = "the secret store refused access: ";

fn keyring_error(error: keyring::Error) -> String {
    match error {
        keyring::Error::NoStorageAccess(_) => format!("{KEYRING_REFUSED}{error}"),
        other => other.to_string(),
    }
}

/// The real OS-keyring adapter.
struct KeyringStore;

impl SecretStore for KeyringStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| e.to_string())?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(keyring_error(e)),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        keyring::Entry::new(KEYRING_SERVICE, account)
            .map_err(|e| e.to_string())?
            .set_password(secret)
            .map_err(keyring_error)
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| e.to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(keyring_error(e)),
        }
    }
}

/// Whether an access only reads the store or changes it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
}

/// The store every command and the engine's `VaultSecrets` port go through
/// for `root`'s secrets. `hosted_server` names the server a hosted access is
/// for, so a QA write can tell the keyring which hosted entries went stale.
fn secret_store<'s>(
    device: &'s DeviceSecretStore,
    root: &Path,
    access: Access,
    hosted_server: Option<&str>,
) -> Result<&'s dyn SecretStore, String> {
    #[cfg(debug_assertions)]
    let qa = qa_store::from_env();
    #[cfg(not(debug_assertions))]
    let qa = None;
    resolve_store(qa, device, root, access, hosted_server)
}

/// The store this process uses, resolved at every access rather than held: a
/// QA write must mark the keyring stale, and a keyring access must discard
/// what a QA run left stale, each time.
struct ProcessStore {
    device: DeviceSecretStore,
    root: std::path::PathBuf,
    server: String,
}

impl SecretStore for ProcessStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        secret_store(&self.device, &self.root, Access::Read, Some(&self.server))?.get(account)
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        secret_store(&self.device, &self.root, Access::Write, Some(&self.server))?
            .set(account, secret)
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        secret_store(&self.device, &self.root, Access::Write, Some(&self.server))?.delete(account)
    }
}

/// The notes root an account is built from, which must be absolute: see the
/// module header.
fn absolute(root: &Path) -> Result<&Path, String> {
    if root.is_absolute() {
        Ok(root)
    } else {
        Err(format!(
            "{} is not an absolute notes folder; no secret is kept for it",
            root.display()
        ))
    }
}

fn account_for(root: &Path) -> Result<String, String> {
    Ok(absolute(root)?.to_string_lossy().into_owned())
}

// Pure command bodies: derive the per-vault account and hit the store. Tested
// directly against an in-memory `SecretStore` in the `#[cfg(test)]` module.

fn get_impl(store: &dyn SecretStore, root: &Path) -> Result<Option<String>, String> {
    store.get(&account_for(root)?)
}

fn set_impl(store: &dyn SecretStore, root: &Path, secret: &str) -> Result<(), String> {
    store.set(&account_for(root)?, secret)
}

fn delete_impl(store: &dyn SecretStore, root: &Path) -> Result<(), String> {
    store.delete(&account_for(root)?)
}

/// Bytes in a vault key — the symmetric key the sync engine encrypts notes
/// with, not anything derived from it at read time.
const VAULT_KEY_BYTES: usize = 32;

/// One hosted secret's keyring entry: its slot, the server that issued it and
/// the notes root, as `<slot>|<server>|<root>`. A server address never holds a
/// `|` unescaped, so no two triples share an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostedSlot {
    VaultKey,
    /// The hosted session token. Not `session-token:`, which is the
    /// self-hosted token the webview reads (see the module header).
    Session,
    StorageRefreshToken,
    RegionEndpoint,
    /// The FUTO account the vault key belongs to.
    VaultAccount,
    /// The sign-in in progress: PKCE verifier, `state` and redirect address.
    PendingSignIn,
    /// A recovery key this device issued and the person has not yet confirmed
    /// saving, as the engine's opaque record. A secret, kept beside the vault
    /// key.
    PendingRecoveryKey,
    /// Present while the next sign-in must ask for credentials: set by
    /// signing out, cleared by a completed sign-in. Not a secret.
    FreshSignIn,
}

impl HostedSlot {
    const ALL: [Self; 8] = [
        Self::VaultKey,
        Self::Session,
        Self::StorageRefreshToken,
        Self::RegionEndpoint,
        Self::VaultAccount,
        Self::PendingSignIn,
        Self::PendingRecoveryKey,
        Self::FreshSignIn,
    ];

    fn prefix(self) -> &'static str {
        match self {
            Self::VaultKey => "vault-key",
            Self::Session => "hosted-session",
            Self::StorageRefreshToken => "storage-refresh",
            Self::RegionEndpoint => "region-endpoint",
            Self::VaultAccount => "vault-account",
            Self::PendingSignIn => "sign-in-pending",
            Self::PendingRecoveryKey => "recovery-key-pending",
            Self::FreshSignIn => "sign-in-fresh",
        }
    }

    fn account(self, server: &str, root: &Path) -> String {
        format!("{}|{server}|{}", self.prefix(), root.to_string_lossy())
    }
}

fn session_token_account_for(root: &Path) -> Result<String, String> {
    Ok(format!(
        "session-token:{}",
        absolute(root)?.to_string_lossy()
    ))
}

fn session_token_get_impl(store: &dyn SecretStore, root: &Path) -> Result<Option<String>, String> {
    store.get(&session_token_account_for(root)?)
}

fn session_token_set_impl(store: &dyn SecretStore, root: &Path, token: &str) -> Result<(), String> {
    store.set(&session_token_account_for(root)?, token)
}

fn session_token_delete_impl(store: &dyn SecretStore, root: &Path) -> Result<(), String> {
    store.delete(&session_token_account_for(root)?)
}

#[tauri::command]
pub async fn e2ee_password_get(app: AppHandle) -> Result<Option<String>, String> {
    let root = crate::vault_location::root(&app)?;
    let device = device_store(&app)?;
    blocking(move || get_impl(secret_store(&device, &root, Access::Read, None)?, &root)).await
}

#[tauri::command]
pub async fn e2ee_password_set(app: AppHandle, password: String) -> Result<(), String> {
    let root = crate::vault_location::root(&app)?;
    let device = device_store(&app)?;
    blocking(move || {
        set_impl(
            secret_store(&device, &root, Access::Write, None)?,
            &root,
            &password,
        )
    })
    .await
}

#[tauri::command]
pub async fn e2ee_password_delete(app: AppHandle) -> Result<(), String> {
    let root = crate::vault_location::root(&app)?;
    let device = device_store(&app)?;
    blocking(move || delete_impl(secret_store(&device, &root, Access::Write, None)?, &root)).await
}

#[tauri::command]
pub async fn e2ee_session_token_get(app: AppHandle) -> Result<Option<String>, String> {
    let root = crate::vault_location::root(&app)?;
    let device = device_store(&app)?;
    blocking(move || {
        session_token_get_impl(secret_store(&device, &root, Access::Read, None)?, &root)
    })
    .await
}

#[tauri::command]
pub async fn e2ee_session_token_set(app: AppHandle, token: String) -> Result<(), String> {
    let root = crate::vault_location::root(&app)?;
    let device = device_store(&app)?;
    blocking(move || {
        session_token_set_impl(
            secret_store(&device, &root, Access::Write, None)?,
            &root,
            &token,
        )
    })
    .await
}

#[tauri::command]
pub async fn e2ee_session_token_delete(app: AppHandle) -> Result<(), String> {
    let root = crate::vault_location::root(&app)?;
    let device = device_store(&app)?;
    blocking(move || {
        session_token_delete_impl(secret_store(&device, &root, Access::Write, None)?, &root)
    })
    .await
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod webview_scope_tests;
