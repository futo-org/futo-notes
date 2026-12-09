//! Connecting sync from the unlocked vault, signing out, and restoring a saved session.

use super::*;

impl HostedSetup {
    /// Hands this device's hosted secrets to the sync engine, so cycles can
    /// run. The step after [`SetupStep::Ready`], and the mirror image of
    /// [`HostedSetup::sign_out`].
    ///
    /// Every door out of the wizard ends here — creating the vault, a recovery
    /// key, or a paired device — because all three end with the same two
    /// secrets in the same place. It is safe to call again: connecting an
    /// already-connected session rebuilds it from the same facts, which is what
    /// makes it callable whenever a shell notices the vault is unlocked rather
    /// than only at the one moment it became so.
    ///
    /// Refuses rather than half-connecting: a device with no vault key is
    /// [`HostedError::VaultLocked`], and one with no session is
    /// [`HostedError::NotSignedIn`].
    ///
    /// This is also where a device stops being a self-hosted one. Reaching the
    /// line below means all three hosted facts are in hand — a live session, a
    /// vault key, a collection — which is the first moment it is certain the
    /// wizard actually finished, so the self-hosted sync password goes
    /// ([`VaultSecrets::delete_sync_password`]). Before that line and not
    /// after, for two reasons: opening the hosted screen on a self-hosted
    /// device must not cost someone the password they still need, and a
    /// connect that then fails because the phone is offline must still leave
    /// the next launch resuming *this* vault rather than dialing the old
    /// server.
    pub async fn connect_sync(&self, sync: &SyncSession, root: &Path) -> Result<(), HostedError> {
        let session = self
            .restored_session()
            .await?
            .ok_or(HostedError::NotSignedIn)?;
        let vault_key = self
            .stored_vault_key()
            .await?
            .ok_or(HostedError::VaultLocked)?;
        let collection_id = self.collection().await?;
        let secrets = self.secrets()?;
        // The transport is the server's to name (`blob_storage`), never this
        // device's guess from the address or the sign-in mode.
        let regional = self
            .http()?
            .capabilities()
            .await
            .map_err(hosted_error)?
            .regional_blobs;
        if regional
            && blocking_secrets(Arc::clone(&secrets), |store| store.storage_refresh_token())
                .await?
                .is_none()
        {
            // Without the refresh token no note could move: a sign-in, not a
            // half-connected session.
            return Err(HostedError::SignInAgain);
        }
        blocking_secrets(Arc::clone(&secrets), |store| store.delete_sync_password()).await?;
        sync.connect_hosted(
            root,
            crate::HostedCredentials {
                server_url: self.server_url().to_owned(),
                token: session.token,
                user_id: session.user_id,
                collection_id,
                vault_key,
                regional_storage: regional.then_some(secrets),
            },
        )
        .await
        .map_err(|error| HostedError::Server(error.to_string()))
    }

    /// Whether this device has a hosted vault it can resume: the vault key,
    /// the session token and the storage refresh token all in the secret
    /// store, read locally with no request of any kind.
    ///
    /// This is the cold-start question, and it is deliberately not
    /// [`HostedSetup::current_step`] or [`HostedSetup::connect_sync`] — both of
    /// those validate the saved token with `current_user` and resolve the
    /// collection, so on a fresh process both reach the network before they can
    /// answer anything. A shell restoring a session at launch has to know
    /// whether this vault is hosted *before* it is willing to spend a round
    /// trip, and offline it has to know without one at all.
    ///
    /// All or nothing: a token with no vault key cannot decrypt, a vault key
    /// with no token cannot authenticate, and without the storage refresh
    /// token no blob can move, so none of them alone is a session to resume.
    /// A setup with no secret store attached refuses rather than answering
    /// `false`, which a shell would read as "not hosted".
    pub async fn has_saved_vault(&self) -> Result<bool, HostedError> {
        let secrets = self.secrets()?;
        blocking_secrets(secrets, |store| {
            Ok(store.vault_key()?.is_some()
                && store.session_token()?.is_some()
                && store.storage_refresh_token()?.is_some())
        })
        .await
    }

    /// Adopts a session minted outside [`HostedSetup::complete_sign_in`]:
    /// reads the account it belongs to, then keeps it exactly as a finished
    /// sign-in does. Test plumbing for harnesses that sign in on their own.
    #[doc(hidden)]
    pub async fn adopt_session(
        &self,
        token: &str,
        storage_refresh_token: &str,
    ) -> Result<HostedSession, HostedError> {
        let account = self.http()?.token(token.to_owned()).account().await?;
        self.keep_session(
            token.to_owned(),
            storage_refresh_token.to_owned(),
            crate::server::UserBody {
                id: account.user_id,
                email: account.email,
                name: account.name,
            },
        )
        .await
    }

    /// Keeps what a finished sign-in hands over: the storage refresh token,
    /// then the session token, both in the secret store before the caller
    /// sees the session. The refresh token first, so a device that dies
    /// between the two holds a refresh token and no session — a sign-in
    /// again — rather than a session that cannot move a note.
    ///
    /// **A vault key belongs to one account.** While this device holds one,
    /// a session for any other account is refused
    /// ([`HostedError::SignInAccountChanged`]) and signed out again, and
    /// nothing of it is kept: pairing that key with another account's vault
    /// would upload one person's notes into the other's account and leave
    /// the other's unreadable. Signing out first is how a device changes
    /// accounts.
    ///
    /// The session this device held before, if any, is signed out: a second
    /// sign-in (to confirm it is you before deleting the account, or after the
    /// old one expired) must not leave a forgotten session, still able to buy
    /// storage tokens, in the devices list. A new session that could not be
    /// kept is signed out the same way. Both best-effort.
    pub(in crate::hosted) async fn keep_session(
        &self,
        token: String,
        storage_refresh_token: String,
        user: crate::server::UserBody,
    ) -> Result<HostedSession, HostedError> {
        let secrets = self.secrets()?;
        let (kept_token, user_id) = (token.clone(), user.id.clone());
        let kept = blocking_secrets(secrets, move |store| {
            let _writes = crate::hosted::secrets::secret_writes();
            if store.vault_key()?.is_some() {
                if let Some(owner) = store.vault_account()? {
                    if owner != user_id {
                        return Ok(Err(HostedError::SignInAccountChanged));
                    }
                }
            }
            let previous = store.session_token()?;
            store.set_storage_refresh_token(&storage_refresh_token)?;
            store.set_session_token(&kept_token)?;
            Ok(Ok(previous))
        })
        .await;
        let previous = match kept {
            Ok(Ok(previous)) => previous,
            Ok(Err(refused)) | Err(refused) => {
                self.logout_quietly(token).await;
                return Err(refused);
            }
        };
        let session = HostedSession {
            user_id: user.id,
            email: user.email,
            name: user.name,
            token,
        };
        *self.session.lock().expect("hosted session lock") = Some(session.clone());
        if let Some(previous) = previous.filter(|previous| *previous != session.token) {
            self.logout_quietly(previous).await;
        }
        Ok(session)
    }

    async fn logout_quietly(&self, token: String) {
        if let Ok(http) = self.http() {
            let _ = http.token(token).logout().await;
        }
    }

    /// Signs out: revoke the session on the server (which revokes the storage
    /// refresh token bound to it), forget every hosted secret, and
    /// demote this vault's sync state exactly as disconnect does — one action,
    /// with no locked-but-signed-in halfway state left behind (ADR 0003,
    /// decision 9). The notes on disk are untouched. The next sign-in on this
    /// device asks for credentials (`prompt=login`); the shell then ends the
    /// identity provider's session in its browser
    /// ([`HostedSetup::signed_out_page`]).
    ///
    /// The server call is best-effort. A person who taps Sign out on a plane
    /// is signed out of this device either way; the session ages out on its
    /// own.
    pub async fn sign_out(&self, sync: &SyncSession, root: &Path) -> Result<(), HostedError> {
        self.forget_everything(sync, root).await
    }

    /// Whether this device holds anything of a hosted vault — its key, the
    /// account the key belongs to, a session or a storage refresh token —
    /// read locally with no request. What decides whether the sign-in screen
    /// offers "Forget this vault": a device that holds none of them has
    /// nothing to forget.
    ///
    /// A slot the store refuses to read counts as held: forgetting only
    /// deletes, so it is the way out of a store that cannot read one of its
    /// own entries, and hiding it then would leave no way out at all.
    pub async fn holds_vault(&self) -> Result<bool, HostedError> {
        let secrets = self.secrets()?;
        blocking_secrets(secrets, |store| {
            let held = |read: Result<bool, String>| read.unwrap_or(true);
            Ok(held(store.vault_key().map(|key| key.is_some()))
                || held(store.vault_account().map(|account| account.is_some()))
                || held(store.session_token().map(|token| token.is_some()))
                || held(store.storage_refresh_token().map(|token| token.is_some())))
        })
        .await
    }

    /// "Forget this vault", offered on the sign-in screen: the same sequence
    /// as [`HostedSetup::sign_out`] — revoke whatever session this device
    /// still holds (best-effort), forget the vault key, the account it belongs
    /// to, the session and storage refresh tokens, the region endpoint, any
    /// sign-in in progress and any recovery key still to save, and demote this
    /// vault's sync state as disconnect does. The notes on disk stay.
    ///
    /// It exists for a device that can no longer sign out because it is no
    /// longer signed in: one revoked from another device keeps its vault key
    /// and the account it belongs to, so a sign-in to any other account is
    /// refused ([`HostedError::SignInAccountChanged`]). Forgetting is how that
    /// device changes accounts. One Rust sequence so no shell stitches the
    /// deletes together, and none can forget the key but keep the account
    /// that pins it.
    pub async fn forget_vault(&self, sync: &SyncSession, root: &Path) -> Result<(), HostedError> {
        self.forget_everything(sync, root).await
    }

    async fn forget_everything(&self, sync: &SyncSession, root: &Path) -> Result<(), HostedError> {
        if let Ok(http) = self.authorized().await {
            let _ = http.logout().await;
        }
        *self.session.lock().expect("hosted session lock") = None;
        *self.collection_id.lock().expect("hosted collection lock") = None;

        let secrets = self.secrets()?;
        let forgotten = blocking_secrets(secrets, |store| {
            let _writes = crate::hosted::secrets::secret_writes();
            // The key before the account that pins it, and the account only
            // once the key is gone: a refused key delete must not leave a key
            // with no owner, which any account's sign-in would then accept.
            let key = store.delete_vault_key();
            let account = match key {
                Ok(()) => store.delete_vault_account(),
                Err(_) => Ok(()),
            };
            let token = store.delete_session_token();
            let refresh = store.delete_storage_refresh_token();
            let endpoint = store.delete_region_endpoint();
            let pending = store.delete_pending_sign_in();
            let recovery = store.delete_pending_recovery_key();
            // The person chose to leave: the next sign-in asks for
            // credentials. Best-effort, and never a reason to report the
            // sign-out failed.
            let _ = store.set_fresh_sign_in(true);
            key.and(account)
                .and(token)
                .and(refresh)
                .and(endpoint)
                .and(pending)
                .and(recovery)
        })
        .await;

        sync.disconnect(root)
            .await
            .map_err(|error| HostedError::Server(error.to_string()))?;
        forgotten
    }

    /// This attempt's collection, once one has been resolved.
    pub fn collection_id(&self) -> Option<String> {
        self.collection_id
            .lock()
            .expect("hosted collection lock")
            .clone()
    }

    /// The session this setup is acting as, adopting the token this device
    /// saved if the attempt has none of its own.
    pub(in crate::hosted) async fn restored_session(
        &self,
    ) -> Result<Option<HostedSession>, HostedError> {
        if let Some(session) = self.session() {
            return Ok(Some(session));
        }
        self.signed_in_account().await?;
        Ok(self.session())
    }

    /// The account this device is signed in to, checking the saved token with
    /// `GET /api/account` — which, unlike the sync routes, answers while a
    /// deletion is pending, so a device can still reach restore. A saved
    /// token the server no longer accepts is deleted rather than retried on
    /// every start; the vault key is left exactly where it is, because an
    /// expired session is a trip to the browser and never a vault reset.
    pub(in crate::hosted) async fn signed_in_account(
        &self,
    ) -> Result<Option<Account>, HostedError> {
        let token = match self.session() {
            Some(session) => session.token,
            None => {
                // A setup with no secret store has nothing saved to adopt;
                // only the steps that must keep a secret refuse outright.
                let Some(secrets) = self.secrets.clone() else {
                    return Ok(None);
                };
                let Some(token) = blocking_secrets(secrets, |store| store.session_token()).await?
                else {
                    return Ok(None);
                };
                token
            }
        };
        match self.http()?.token(token.clone()).signed_in_account().await {
            Ok(Some(account)) => {
                *self.session.lock().expect("hosted session lock") = Some(HostedSession {
                    user_id: account.user_id.clone(),
                    email: account.email.clone(),
                    name: account.name.clone(),
                    token,
                });
                Ok(Some(account))
            }
            // The server named this session dead (`invalid_session`). A bare
            // 401 from something in between — a captive portal, a proxy — is
            // `SignInAgain` for now and keeps the token for the next try.
            Ok(None) => {
                *self.session.lock().expect("hosted session lock") = None;
                if let Some(secrets) = self.secrets.clone() {
                    // Only the token that failed: a sign-in that finished
                    // meanwhile keeps its own.
                    blocking_secrets(secrets, move |store| {
                        let _writes = crate::hosted::secrets::secret_writes();
                        match store.session_token()? {
                            Some(stored) if stored == token => store.delete_session_token(),
                            _ => Ok(()),
                        }
                    })
                    .await?;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}
