//! The two vault doors and the step the wizard is on.
//!
//! After sign-in a person either creates a vault — one button; the engine
//! makes the vault key and a recovery key, and the person saves the recovery
//! key — or unlocks one that already exists, by recovery key or from a device
//! that already holds the key. Either way the device ends up holding the
//! 32-byte vault key and the session token, and never asks again. There is no
//! vault password.
//!
//! **Which step to show is computed, never remembered.** [`HostedSetup::current_step`]
//! reads facts — is there a session, may the account write, does the vault
//! have key material, does this device hold the key, is there a recovery key
//! this device issued and the person has not yet confirmed saving — and
//! answers from those alone. Nothing about where the person got to is written
//! down, so quitting halfway and reopening lands on the right screen by
//! construction rather than by a saved cursor that can disagree with the
//! server.

use std::path::Path;
use std::sync::Arc;

use futo_notes_core::e2ee::{self, E2eeError, KeyMaterial, RecoveryKey, KEY_BYTES};

mod key_material;
mod pending;
mod rewrap;
mod session;

use super::secrets::VaultSecrets;
use super::{Account, HostedError, HostedSession, HostedSetup};
use crate::server::{hosted_error, KeyRewrap};
use crate::session::SyncSession;
pub(super) use key_material::blocking_secrets;
use key_material::{blocking, crypto};
use pending::PendingRecoveryKey;
pub use pending::RecoveryKeyToSave;

/// Which screen the wizard is on, derived from server facts and this device's
/// secret store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupStep {
    /// No session: "Sign in with FUTO".
    SignIn,
    /// The account is scheduled for deletion. Nothing syncs until it is
    /// restored; `purge_at` (RFC 3339) is when that stops being possible.
    PendingDeletion { purge_at: String },
    /// Signed in, with no storage region yet. No longer returned:
    /// [`HostedSetup::current_step`] chooses the region itself. Kept until
    /// the shells drop their region screens.
    ChooseRegion,
    /// Signed in, no vault yet, and the deployment sells subscriptions that
    /// this account does not have. Creating a vault is an entitlement-gated
    /// write, which is why this step cannot be skipped in the no-vault shape.
    /// An account that already has a vault is never sent here: reads, pairing
    /// and unlocking are not gated, so a lapsed account still unlocks and
    /// reads.
    Subscribe,
    /// Signed in and entitled, no vault yet: one button, "Create vault".
    CreateVault,
    /// This device holds a recovery key the person has not yet confirmed
    /// saving. The key itself is read with
    /// [`HostedSetup::recovery_key_to_save`], never carried here, so a logged
    /// step cannot leak it.
    SaveRecoveryKey,
    /// The vault exists and this device does not hold its key: unlock by
    /// recovery key, when `has_recovery_key`, or from a paired device.
    Unlock { has_recovery_key: bool },
    /// Signed in, unlocked, and holding the key. Nothing left to ask.
    Ready,
}

impl HostedSetup {
    /// Attaches this device's secret store. Without one the setup can still
    /// probe, sign in, and read billing, but every step that keeps or reads a
    /// secret refuses — there would be nowhere to put the vault key.
    pub fn with_secrets(mut self, secrets: Arc<dyn VaultSecrets>) -> Self {
        self.secrets = Some(secrets);
        self
    }

    /// Which screen to show, read from the server and this device and from
    /// nothing remembered: the account (is there a session, is a deletion
    /// pending), whether the vault has key material, whether this device holds
    /// the vault key or a recovery key still to save, and — only when there is
    /// no vault — whether this deployment sells subscriptions and the account
    /// has one. An account with no region gets one here, the closest
    /// (`choose_closest_region`), so no step asks for it.
    ///
    /// Two of its answers write. A recovery key still to save whose vault key
    /// this device does not hold yet — a create killed between the server's
    /// write and the keychain's — has its vault key kept here. And a device
    /// holding the key of a vault an earlier client wrapped under a vault
    /// password replaces that wrapping (see `upgrade_legacy_vault`).
    pub async fn current_step(&self) -> Result<SetupStep, HostedError> {
        // This device's own fact first: a setup with nowhere to keep a vault
        // key says so before spending a round trip finding out.
        let held_key = self.stored_vault_key().await?;
        let Some(account) = self.signed_in_account().await? else {
            return Ok(SetupStep::SignIn);
        };
        if let Some(deletion) = account.deletion {
            return Ok(SetupStep::PendingDeletion {
                purge_at: deletion.purge_at,
            });
        }
        // Nobody is asked where to store their notes: the region this
        // device reaches fastest is chosen here, once, and setup moves on.
        if account.region.is_none() {
            self.choose_closest_region().await?;
        }
        let collection = self.collection().await?;
        if let Some(material) = self.key_material(&collection).await? {
            return self.step_for_vault(material, held_key).await;
        }
        // No vault. A recovery key left over from a create that never landed
        // is left alone: `create_vault` writes over it.
        let sells_subscriptions = self
            .http()?
            .capabilities()
            .await
            .map_err(hosted_error)?
            .billing;
        Ok(
            if sells_subscriptions && !self.billing_status().await?.entitled {
                SetupStep::Subscribe
            } else {
                SetupStep::CreateVault
            },
        )
    }

    /// The step once the vault exists.
    async fn step_for_vault(
        &self,
        material: KeyMaterial,
        held_key: Option<[u8; KEY_BYTES]>,
    ) -> Result<SetupStep, HostedError> {
        if let Some(stored) = self.stored_pending_recovery_key().await? {
            let opened = match PendingRecoveryKey::decode(&stored) {
                Some(pending) => {
                    let material = material.clone();
                    blocking(move || pending.open(&material)).await?
                }
                None => None,
            };
            match opened {
                Some(vault_key) => {
                    if held_key != Some(vault_key) {
                        self.keep(vault_key).await?;
                    }
                    return Ok(SetupStep::SaveRecoveryKey);
                }
                // Replaced from another device since, or written by a create
                // or a rotation that never landed: nothing it opens is left.
                None => self.forget_pending_recovery_key().await?,
            }
        }
        if held_key.is_none() {
            return Ok(SetupStep::Unlock {
                has_recovery_key: material.opens_with_recovery_key(),
            });
        }
        if material.is_legacy_password_envelope() {
            if let Some(step) = self.upgrade_legacy_vault(&material).await {
                return Ok(step);
            }
        }
        Ok(SetupStep::Ready)
    }

    /// Creates this account's vault: a fresh 32-byte key wrapped under a fresh
    /// recovery key, written to the server as its whole key material. There is
    /// no password.
    ///
    /// The recovery key is not returned. It is kept in this device's secret
    /// store until the person confirms saving it, so the next
    /// [`HostedSetup::current_step`] is [`SetupStep::SaveRecoveryKey`] and
    /// [`HostedSetup::recovery_key_to_save`] reads it — on this launch or any
    /// later one.
    ///
    /// **Order matters.** The recovery key is written to the secret store
    /// before the server write, and the vault key only after it. A process
    /// killed between the server write and the vault key's is then still
    /// recoverable: the next `current_step` opens the server's material with
    /// the stored recovery key and keeps the vault key. And the vault key is
    /// never kept before the server holds a wrapping of it, so a cold start
    /// can never sync with a key that is not the vault's.
    pub async fn create_vault(&self) -> Result<(), HostedError> {
        let collection = self.collection().await?;
        if self.key_material(&collection).await?.is_some() {
            return Err(HostedError::VaultAlreadyExists);
        }

        let (vault_key, recovery_key, material) = blocking(|| {
            let vault_key = e2ee::generate_vault_key();
            let recovery_key = RecoveryKey::generate();
            let material = e2ee::wrap_vault_key_with_recovery_key(&vault_key, &recovery_key)?;
            Ok::<_, E2eeError>((vault_key, recovery_key, material))
        })
        .await?
        .map_err(crypto)?;

        self.set_pending_recovery_key(PendingRecoveryKey::new(&recovery_key, false))
            .await?;
        // A claim that carries no revision token never overwrites: the server
        // answers with the authoritative material, which is someone else's if
        // two devices claimed at once. Ours or not decides whether this vault
        // key is the vault's key at all.
        let stored = match self.put_key_material(&collection, &material).await {
            Ok(stored) => stored,
            Err(error) => return Err(self.abandon_pending_recovery_key(error).await),
        };
        if stored.encrypted_vault_key != material.encrypted_vault_key {
            return Err(self
                .abandon_pending_recovery_key(HostedError::VaultAlreadyExists)
                .await);
        }

        self.keep(vault_key).await
    }

    /// Unlocks an existing vault with its recovery key, and keeps the key.
    /// Either version of recovery key, in the primary fields or in the
    /// recovery envelope an earlier client wrote.
    ///
    /// What the person typed is parsed first, so a mistyped character is
    /// reported as the typo it is — before the vault's key material is
    /// fetched, and with nothing sent anywhere (parent spec user story 18).
    pub async fn unlock_with_recovery_key(&self, typed: &str) -> Result<(), HostedError> {
        let recovery_key = RecoveryKey::parse(typed).map_err(|error| match error {
            E2eeError::RecoveryKeyCheck => HostedError::RecoveryKeyTypo,
            _ => HostedError::RecoveryKeyFormat,
        })?;
        let material = self.vault_material().await?;
        let vault_key =
            blocking(move || e2ee::unwrap_vault_key_with_recovery_key(&recovery_key, &material))
                .await?
                .map_err(|error| match error {
                    E2eeError::BadRecoveryKey => HostedError::WrongRecoveryKey,
                    E2eeError::NoRecoveryEnvelope => HostedError::NoRecoveryKey,
                    other => crypto(other),
                })?;
        self.keep(vault_key).await
    }
}
