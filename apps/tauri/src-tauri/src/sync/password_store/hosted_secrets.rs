//! This vault's hosted secrets, as the sync engine's `VaultSecrets` port.

use std::path::Path;

use super::{
    absolute, delete_impl, hosted_device_store_at, session_token_delete_impl, HostedSlot,
    ProcessStore, SecretStore, VAULT_KEY_BYTES,
};

/// This vault's hosted secrets in the OS keyring (or the debug-only QA memory
/// store), as the engine's port.
///
/// One instance is scoped to one notes root and one hosted server. The root is
/// what keeps the debug (`fake-notes`) and production (`futo-notes`) vaults —
/// and every worktree's `FUTO_NOTES_DATA_DIR` — reading independent entries
/// (M3); the server is what keeps a secret from being sent anywhere but where
/// it came from.
///
/// It also reaches the self-hosted password and session token, which the
/// engine clears when a hosted session starts. Those are not hosted secrets:
/// they are the *other* credential, and the two are exclusive.
pub(crate) struct KeyringVaultSecrets {
    pub(super) root: std::path::PathBuf,
    pub(super) server: String,
    pub(super) store: Box<dyn SecretStore + Send + Sync>,
}

impl KeyringVaultSecrets {
    /// `server` is the setup's own normalized address
    /// (`HostedSetup::server_url`). `data_dir` is [`data_dir`]'s answer, where
    /// a machine with no OS secret store keeps its fallback file.
    pub(crate) fn for_vault(
        root: std::path::PathBuf,
        server: &str,
        data_dir: &Path,
    ) -> Result<Self, String> {
        absolute(&root)?;
        Ok(Self {
            store: Box::new(ProcessStore {
                device: hosted_device_store_at(data_dir, root.clone()),
                root: root.clone(),
                server: server.to_owned(),
            }),
            root,
            server: server.to_owned(),
        })
    }

    fn account(&self, slot: HostedSlot) -> String {
        slot.account(&self.server, &self.root)
    }

    fn get(&self, slot: HostedSlot) -> Result<Option<String>, String> {
        self.store.get(&self.account(slot))
    }

    /// Overwrites in place; see the module header.
    fn set(&self, slot: HostedSlot, secret: &str) -> Result<(), String> {
        self.store.set(&self.account(slot), secret)
    }

    fn delete(&self, slot: HostedSlot) -> Result<(), String> {
        self.store.delete(&self.account(slot))
    }
}

impl futo_notes_sync::VaultSecrets for KeyringVaultSecrets {
    // The keyring stores strings, so the key travels as lowercase hex. A stored
    // entry that is not 32 bytes of hex is an error rather than a silently short
    // key: a caller that encrypted notes with it would produce unreadable objects.
    fn vault_key(&self) -> Result<Option<[u8; VAULT_KEY_BYTES]>, String> {
        let Some(encoded) = self.get(HostedSlot::VaultKey)? else {
            return Ok(None);
        };
        let bytes =
            hex::decode(&encoded).map_err(|e| format!("stored vault key is not hex: {e}"))?;
        let key: [u8; VAULT_KEY_BYTES] = bytes.try_into().map_err(|bytes: Vec<u8>| {
            format!(
                "stored vault key is {} bytes, expected {VAULT_KEY_BYTES}",
                bytes.len()
            )
        })?;
        Ok(Some(key))
    }

    fn set_vault_key(&self, key: &[u8; VAULT_KEY_BYTES]) -> Result<(), String> {
        self.set(HostedSlot::VaultKey, &hex::encode(key))
    }

    fn delete_vault_key(&self) -> Result<(), String> {
        self.delete(HostedSlot::VaultKey)
    }

    fn session_token(&self) -> Result<Option<String>, String> {
        self.get(HostedSlot::Session)
    }

    fn set_session_token(&self, token: &str) -> Result<(), String> {
        self.set(HostedSlot::Session, token)
    }

    fn delete_session_token(&self) -> Result<(), String> {
        self.delete(HostedSlot::Session)
    }

    fn storage_refresh_token(&self) -> Result<Option<String>, String> {
        self.get(HostedSlot::StorageRefreshToken)
    }

    fn set_storage_refresh_token(&self, token: &str) -> Result<(), String> {
        self.set(HostedSlot::StorageRefreshToken, token)
    }

    fn delete_storage_refresh_token(&self) -> Result<(), String> {
        self.delete(HostedSlot::StorageRefreshToken)
    }

    fn region_endpoint(&self) -> Result<Option<String>, String> {
        self.get(HostedSlot::RegionEndpoint)
    }

    fn set_region_endpoint(&self, endpoint: &str) -> Result<(), String> {
        self.set(HostedSlot::RegionEndpoint, endpoint)
    }

    fn delete_region_endpoint(&self) -> Result<(), String> {
        self.delete(HostedSlot::RegionEndpoint)
    }

    fn vault_account(&self) -> Result<Option<String>, String> {
        self.get(HostedSlot::VaultAccount)
    }

    fn set_vault_account(&self, user_id: &str) -> Result<(), String> {
        self.set(HostedSlot::VaultAccount, user_id)
    }

    fn delete_vault_account(&self) -> Result<(), String> {
        self.delete(HostedSlot::VaultAccount)
    }

    fn pending_sign_in(&self) -> Result<Option<String>, String> {
        self.get(HostedSlot::PendingSignIn)
    }

    fn set_pending_sign_in(&self, pending: &str) -> Result<(), String> {
        self.set(HostedSlot::PendingSignIn, pending)
    }

    fn delete_pending_sign_in(&self) -> Result<(), String> {
        self.delete(HostedSlot::PendingSignIn)
    }

    fn pending_recovery_key(&self) -> Result<Option<String>, String> {
        self.get(HostedSlot::PendingRecoveryKey)
    }

    fn set_pending_recovery_key(&self, pending: &str) -> Result<(), String> {
        self.set(HostedSlot::PendingRecoveryKey, pending)
    }

    fn delete_pending_recovery_key(&self) -> Result<(), String> {
        self.delete(HostedSlot::PendingRecoveryKey)
    }

    fn fresh_sign_in(&self) -> Result<bool, String> {
        Ok(self.get(HostedSlot::FreshSignIn)?.is_some())
    }

    fn set_fresh_sign_in(&self, due: bool) -> Result<(), String> {
        if due {
            self.set(HostedSlot::FreshSignIn, "1")
        } else {
            self.delete(HostedSlot::FreshSignIn)
        }
    }

    /// The same per-vault entries the `e2ee_password_*` and
    /// `e2ee_session_token_*` commands read and write — the engine reaches them
    /// here so a hosted connect leaves exactly one sync credential on this
    /// machine, on every platform at once rather than three times over. The
    /// self-hosted session token goes with the password: without it the token
    /// is no credential, and builds before plan M3 kept the hosted session
    /// there, where the webview reads it at every launch.
    fn delete_sync_password(&self) -> Result<(), String> {
        let password = delete_impl(self.store.as_ref(), &self.root);
        let token = session_token_delete_impl(self.store.as_ref(), &self.root);
        password.and(token)
    }
}
