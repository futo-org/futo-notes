//! The recovery key this device issued and the person has not yet confirmed
//! saving.
//!
//! Its presence in the secret store **is** "not yet confirmed": confirming
//! deletes it, and nothing can show the key afterwards. While it is there,
//! [`HostedSetup::current_step`] answers [`SetupStep::SaveRecoveryKey`] on
//! every launch, which is what makes the save screen hard to skip.

use serde::{Deserialize, Serialize};

use super::*;

/// What the save screen shows.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKeyToSave {
    /// Formatted for display: `XXXX-XXXX-…`, 14 groups of 4.
    pub recovery_key: String,
    /// The key replaces one that stops working now ("New recovery key"), so
    /// the screen says so.
    pub replaces_old: bool,
}

/// The key is redacted: a step or a record printed into a log must not hand
/// the vault over.
impl std::fmt::Debug for RecoveryKeyToSave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoveryKeyToSave")
            .field("recovery_key", &"<redacted>")
            .field("replaces_old", &self.replaces_old)
            .finish()
    }
}

/// The record as the engine writes it to the secret store: one opaque JSON
/// string the shell keeps and returns verbatim.
#[derive(Serialize, Deserialize)]
pub(super) struct PendingRecoveryKey {
    key: String,
    replaces_old: bool,
}

impl std::fmt::Debug for PendingRecoveryKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PendingRecoveryKey(<redacted>)")
    }
}

impl PendingRecoveryKey {
    pub(super) fn new(recovery_key: &RecoveryKey, replaces_old: bool) -> Self {
        Self {
            key: recovery_key.to_string(),
            replaces_old,
        }
    }

    /// `None` for a record this engine did not write, which is treated as one
    /// that opens nothing.
    pub(super) fn decode(stored: &str) -> Option<Self> {
        serde_json::from_str(stored).ok()
    }

    fn encode(&self) -> String {
        serde_json::to_string(self).expect("a pending recovery key always serializes")
    }

    /// The vault key, if this recovery key opens `material`.
    pub(super) fn open(&self, material: &KeyMaterial) -> Option<[u8; KEY_BYTES]> {
        let recovery_key = RecoveryKey::parse(&self.key).ok()?;
        e2ee::unwrap_vault_key_with_recovery_key(&recovery_key, material).ok()
    }
}

impl HostedSetup {
    /// The recovery key the save screen shows, or `None` when there is none to
    /// save. Read from this device's secret store, with no request.
    pub async fn recovery_key_to_save(&self) -> Result<Option<RecoveryKeyToSave>, HostedError> {
        let Some(stored) = self.stored_pending_recovery_key().await? else {
            return Ok(None);
        };
        let pending = PendingRecoveryKey::decode(&stored).ok_or_else(|| {
            HostedError::SecretStore("the recovery key kept to save is unreadable".into())
        })?;
        Ok(Some(RecoveryKeyToSave {
            recovery_key: pending.key,
            replaces_old: pending.replaces_old,
        }))
    }

    /// The person says they saved the recovery key: forget it. Nothing can
    /// show it again, and the next [`HostedSetup::current_step`] moves on.
    /// Succeeds when there is nothing to confirm.
    pub async fn confirm_recovery_key_saved(&self) -> Result<(), HostedError> {
        self.forget_pending_recovery_key().await
    }

    /// Whether this device holds a recovery key the person has not confirmed
    /// saving, read locally with no request — the cold-start question, like
    /// [`HostedSetup::has_saved_vault`]. A shell that gets `true` opens the
    /// hosted sync screen, whose step is then [`SetupStep::SaveRecoveryKey`].
    pub async fn has_unsaved_recovery_key(&self) -> Result<bool, HostedError> {
        Ok(self.stored_pending_recovery_key().await?.is_some())
    }

    pub(super) async fn stored_pending_recovery_key(&self) -> Result<Option<String>, HostedError> {
        blocking_secrets(self.secrets()?, |store| store.pending_recovery_key()).await
    }

    pub(super) async fn set_pending_recovery_key(
        &self,
        pending: PendingRecoveryKey,
    ) -> Result<(), HostedError> {
        let encoded = pending.encode();
        blocking_secrets(self.secrets()?, move |store| {
            store.set_pending_recovery_key(&encoded)
        })
        .await
    }

    pub(super) async fn forget_pending_recovery_key(&self) -> Result<(), HostedError> {
        blocking_secrets(self.secrets()?, |store| store.delete_pending_recovery_key()).await
    }

    /// After a create or a rotation failed: forget the recovery key written
    /// for it, unless the write may have landed anyway. A request that never
    /// got an answer (`Network`) may have reached the server, and then that
    /// key is the only way in; the next `current_step` keeps it if it opens
    /// the vault and drops it if not. Answers `error`, whatever the delete
    /// does.
    pub(super) async fn abandon_pending_recovery_key(&self, error: HostedError) -> HostedError {
        if !matches!(error, HostedError::Network(_)) {
            let _ = self.forget_pending_recovery_key().await;
        }
        error
    }
}
