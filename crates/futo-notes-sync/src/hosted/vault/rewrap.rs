//! Issuing a new recovery key, and moving a vault an earlier client wrapped
//! under a vault password onto its recovery key.

use super::*;

impl HostedSetup {
    /// Issues a new recovery key for a vault this device holds the key to
    /// (ADR 0003, decision 10; parent spec user story 32). It asks for no
    /// current secret: the device has the vault key.
    ///
    /// **The old key stops working the moment this lands**: the vault's one
    /// wrapping is replaced by one under the new key. The vault key itself is
    /// unchanged, so every other device carries on untouched.
    ///
    /// Like [`HostedSetup::create_vault`] it returns nothing: the new key is
    /// kept until the person confirms saving it, so the next
    /// [`HostedSetup::current_step`] is [`SetupStep::SaveRecoveryKey`] and
    /// [`RecoveryKeyToSave::replaces_old`] is `true`.
    ///
    /// [`HostedError::VaultKeyChangedElsewhere`] means another device wrote
    /// the key material since this one last read it. Nothing was
    /// overwritten, and calling this again lands.
    pub async fn new_recovery_key(&self) -> Result<(), HostedError> {
        self.issue_recovery_key(true).await
    }

    /// Writes a fresh recovery-key wrapping of the held vault key, guarded by
    /// the material last read. The recovery key is kept to save before the
    /// write and forgotten again if the write is refused.
    async fn issue_recovery_key(&self, replaces_old: bool) -> Result<(), HostedError> {
        let vault_key = self
            .stored_vault_key()
            .await?
            .ok_or(HostedError::VaultLocked)?;
        let known = self.known_material().await?;
        let (recovery_key, material) = blocking(move || {
            let recovery_key = RecoveryKey::generate();
            let material = e2ee::wrap_vault_key_with_recovery_key(&vault_key, &recovery_key)?;
            Ok::<_, E2eeError>((recovery_key, material))
        })
        .await?
        .map_err(crypto)?;

        self.set_pending_recovery_key(PendingRecoveryKey::new(&recovery_key, replaces_old))
            .await?;
        match self.rewrap(&known, material).await {
            Ok(()) => Ok(()),
            Err(error) => Err(self.abandon_pending_recovery_key(error).await),
        }
    }

    /// A vault an earlier client wrapped under a vault password, on a device
    /// that holds its key: replace that wrapping, because a human-chosen
    /// password on the server is open to unlimited offline guessing and
    /// nothing else in this client ever writes key material.
    ///
    /// - With a recovery envelope, it moves into the primary fields byte for
    ///   byte. The person's recovery key keeps working; nothing to show.
    /// - Without one, the vault gets a recovery key, exactly as "New recovery
    ///   key" issues one, and the answer is [`SetupStep::SaveRecoveryKey`].
    ///
    /// Best effort: a lapsed account (`402`), another device's write (`409`,
    /// whose material is adopted) or no network leaves the vault as it was,
    /// and the next `current_step` tries again. `None` is "carry on to
    /// `Ready`"; this never stops a device that can already sync.
    pub(super) async fn upgrade_legacy_vault(&self, material: &KeyMaterial) -> Option<SetupStep> {
        let outcome = match material.recovery_envelope_as_primary() {
            Some(moved) => self.rewrap(material, moved).await.map(|()| None),
            None => self
                .issue_recovery_key(false)
                .await
                .map(|()| Some(SetupStep::SaveRecoveryKey)),
        };
        outcome.unwrap_or_else(|error| {
            futo_notes_core::log_to_stderr!(
                "[hosted] left this vault's password envelope in place for now: {error}"
            );
            None
        })
    }

    /// Writes `material` as the vault's whole key material, guarded by the
    /// revision `known` was read at.
    ///
    /// A stale guard is [`HostedError::VaultKeyChangedElsewhere`] and nothing
    /// else — no retry loop here, because retrying would overwrite whatever
    /// the other device did without anyone being told. What is adopted instead
    /// is the authoritative material the server sent with its refusal, so the
    /// person's own second press writes over that and lands.
    async fn rewrap(
        &self,
        known: &KeyMaterial,
        mut material: KeyMaterial,
    ) -> Result<(), HostedError> {
        let previous = known.key_updated_at.clone().ok_or_else(|| {
            HostedError::Server(
                "the server did not say when this vault's key material was last written".into(),
            )
        })?;
        // The revision token travels as `previous_key_updated_at`; carrying a
        // second copy inside the material would say the same thing twice, in a
        // field the server writes rather than reads.
        material.key_updated_at = None;

        let collection = self.collection().await?;
        let written = self
            .authorized()
            .await?
            .rewrap_key(&collection, &material, &previous)
            .await
            .map_err(hosted_error)?;
        match written {
            KeyRewrap::Written(stored) => {
                self.remember_material(Some(stored));
                Ok(())
            }
            KeyRewrap::Stale(current) => {
                self.remember_material(Some(current));
                Err(HostedError::VaultKeyChangedElsewhere)
            }
        }
    }
}
