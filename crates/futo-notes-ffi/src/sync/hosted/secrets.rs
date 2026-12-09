//! The device's secret store, implemented by each shell, and its engine adapter.

use super::*;

/// Where this device keeps its hosted secrets: the iOS Keychain, Android's
/// `SecureStore`. The engine names the secrets — the vault key, the session
/// token, the rotating storage refresh token, and a sign-in in progress — and
/// the shell that implements this says where they live, scoped to one notes
/// root.
///
/// `set_storage_refresh_token` must be durable when it returns: the engine
/// writes the replacement before it uses the access token that came with it.
/// `pending_sign_in` holds the PKCE verifier while the browser is open, so it
/// is a credential too. `vault_account` is which account the vault key
/// belongs to, so a sign-in to another one is refused. `fresh_sign_in` is not
/// a secret: whether the next sign-in asks for credentials because the person
/// signed out here; sign-out sets it, a completed sign-in clears it.
/// `pending_recovery_key` is a recovery key this device issued and the person
/// has not confirmed saving, as one opaque string the engine wrote: store it
/// beside the vault key and return it verbatim. While it is there the save
/// screen comes back on every launch.
///
/// A missing entry is `null`, never an error — a device that has not been set
/// up is the ordinary case — and deleting something absent succeeds. These
/// run on Tokio workers and may block; they never touch UI.
///
/// `delete_sync_password` is the odd one out: the secret it removes belongs to
/// self-hosted sync, which is app-global on both shells rather than scoped to
/// this notes root. The engine calls it at the one moment a hosted session
/// starts, so a device is never holding both credentials — see
/// `futo_notes_sync::VaultSecrets::delete_sync_password` for why.
#[uniffi::export(callback_interface)]
pub trait VaultSecretStore: Send + Sync {
    fn vault_key(&self) -> Result<Option<Vec<u8>>, SecretStoreError>;
    fn set_vault_key(&self, key: Vec<u8>) -> Result<(), SecretStoreError>;
    fn delete_vault_key(&self) -> Result<(), SecretStoreError>;
    fn session_token(&self) -> Result<Option<String>, SecretStoreError>;
    fn set_session_token(&self, token: String) -> Result<(), SecretStoreError>;
    fn delete_session_token(&self) -> Result<(), SecretStoreError>;
    fn storage_refresh_token(&self) -> Result<Option<String>, SecretStoreError>;
    fn set_storage_refresh_token(&self, token: String) -> Result<(), SecretStoreError>;
    fn delete_storage_refresh_token(&self) -> Result<(), SecretStoreError>;
    fn vault_account(&self) -> Result<Option<String>, SecretStoreError>;
    fn set_vault_account(&self, user_id: String) -> Result<(), SecretStoreError>;
    fn delete_vault_account(&self) -> Result<(), SecretStoreError>;
    fn pending_sign_in(&self) -> Result<Option<String>, SecretStoreError>;
    fn set_pending_sign_in(&self, pending: String) -> Result<(), SecretStoreError>;
    fn delete_pending_sign_in(&self) -> Result<(), SecretStoreError>;
    fn fresh_sign_in(&self) -> Result<bool, SecretStoreError>;
    fn set_fresh_sign_in(&self, due: bool) -> Result<(), SecretStoreError>;
    fn pending_recovery_key(&self) -> Result<Option<String>, SecretStoreError>;
    fn set_pending_recovery_key(&self, pending: String) -> Result<(), SecretStoreError>;
    fn delete_pending_recovery_key(&self) -> Result<(), SecretStoreError>;
    fn delete_sync_password(&self) -> Result<(), SecretStoreError>;
}

/// Adapts a shell's store to the engine's port. The one thing it adds is a
/// length check: a stored key that is not 32 bytes would encrypt notes nothing
/// could read back, so it is an error rather than a silently padded key.
pub(super) struct ShellSecrets(pub(super) Arc<dyn VaultSecretStore>);

impl VaultSecrets for ShellSecrets {
    fn vault_key(&self) -> Result<Option<[u8; 32]>, String> {
        let Some(bytes) = self.0.vault_key().map_err(|error| error.to_string())? else {
            return Ok(None);
        };
        let key: [u8; 32] = bytes.try_into().map_err(|bytes: Vec<u8>| {
            format!("stored vault key is {} bytes, expected 32", bytes.len())
        })?;
        Ok(Some(key))
    }

    fn set_vault_key(&self, key: &[u8; 32]) -> Result<(), String> {
        self.0
            .set_vault_key(key.to_vec())
            .map_err(|error| error.to_string())
    }

    fn delete_vault_key(&self) -> Result<(), String> {
        self.0.delete_vault_key().map_err(|error| error.to_string())
    }

    fn session_token(&self) -> Result<Option<String>, String> {
        self.0.session_token().map_err(|error| error.to_string())
    }

    fn set_session_token(&self, token: &str) -> Result<(), String> {
        self.0
            .set_session_token(token.to_owned())
            .map_err(|error| error.to_string())
    }

    fn delete_session_token(&self) -> Result<(), String> {
        self.0
            .delete_session_token()
            .map_err(|error| error.to_string())
    }

    fn storage_refresh_token(&self) -> Result<Option<String>, String> {
        self.0
            .storage_refresh_token()
            .map_err(|error| error.to_string())
    }

    fn set_storage_refresh_token(&self, token: &str) -> Result<(), String> {
        self.0
            .set_storage_refresh_token(token.to_owned())
            .map_err(|error| error.to_string())
    }

    fn delete_storage_refresh_token(&self) -> Result<(), String> {
        self.0
            .delete_storage_refresh_token()
            .map_err(|error| error.to_string())
    }

    fn vault_account(&self) -> Result<Option<String>, String> {
        self.0.vault_account().map_err(|error| error.to_string())
    }

    fn set_vault_account(&self, user_id: &str) -> Result<(), String> {
        self.0
            .set_vault_account(user_id.to_owned())
            .map_err(|error| error.to_string())
    }

    fn delete_vault_account(&self) -> Result<(), String> {
        self.0
            .delete_vault_account()
            .map_err(|error| error.to_string())
    }

    fn pending_sign_in(&self) -> Result<Option<String>, String> {
        self.0.pending_sign_in().map_err(|error| error.to_string())
    }

    fn set_pending_sign_in(&self, pending: &str) -> Result<(), String> {
        self.0
            .set_pending_sign_in(pending.to_owned())
            .map_err(|error| error.to_string())
    }

    fn delete_pending_sign_in(&self) -> Result<(), String> {
        self.0
            .delete_pending_sign_in()
            .map_err(|error| error.to_string())
    }

    fn fresh_sign_in(&self) -> Result<bool, String> {
        self.0.fresh_sign_in().map_err(|error| error.to_string())
    }

    fn set_fresh_sign_in(&self, due: bool) -> Result<(), String> {
        self.0
            .set_fresh_sign_in(due)
            .map_err(|error| error.to_string())
    }

    fn pending_recovery_key(&self) -> Result<Option<String>, String> {
        self.0
            .pending_recovery_key()
            .map_err(|error| error.to_string())
    }

    fn set_pending_recovery_key(&self, pending: &str) -> Result<(), String> {
        self.0
            .set_pending_recovery_key(pending.to_owned())
            .map_err(|error| error.to_string())
    }

    fn delete_pending_recovery_key(&self) -> Result<(), String> {
        self.0
            .delete_pending_recovery_key()
            .map_err(|error| error.to_string())
    }

    fn delete_sync_password(&self) -> Result<(), String> {
        self.0
            .delete_sync_password()
            .map_err(|error| error.to_string())
    }
}

pub(super) fn engine_secrets(store: Box<dyn VaultSecretStore>) -> Arc<dyn VaultSecrets> {
    Arc::new(ShellSecrets(Arc::from(store)))
}
