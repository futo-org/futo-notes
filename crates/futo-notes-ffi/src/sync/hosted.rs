//! The hosted setup flow, projected to Swift and Kotlin.
//!
//! The engine owns the sequence (`futo_notes_sync::HostedSetup`); this is a
//! thin projection of it. A native shell calls the steps in the order this
//! object hands them out and does only what the engine cannot: open a URL in
//! the platform auth sheet and hand back the redirect it returns to, and run
//! a store purchase sheet.

use std::sync::Arc;

use futo_notes_sync::{self as sync, HostedSetup, VaultSecrets};

use super::{off_caller, SyncClient};

mod errors;
mod secrets;
mod types;

pub use errors::{HostedError, SecretStoreError};
use secrets::engine_secrets;
#[cfg(test)]
use secrets::ShellSecrets;
pub use secrets::VaultSecretStore;
pub use types::{
    hosted_portal_surface, hosted_purchase_surface, hosted_redirect_uri, hosted_return_uri,
    hosted_server_url, hosted_subscription_product_id, min_vault_password_length,
    probe_sign_in_flow, Account, AccountDeletion, AccountUsage, BillingRails, BillingSource,
    BillingStatus, DeviceSession, EntitlementOutcome, HostedDistribution, HostedPortalSurface,
    HostedPurchaseSurface, HostedSession, PairingCode, PairingOutcome, PairingRequest, Region,
    RevokeOutcome, SetupStep, SignInFlow,
};

/// One hosted setup attempt.
#[derive(uniffi::Object)]
pub struct HostedSetupClient {
    setup: HostedSetup,
}

#[uniffi::export(async_runtime = "tokio")]
impl HostedSetupClient {
    /// Against the FUTO hosted service. `secrets` is this device's OS secret
    /// store, scoped to the notes root being set up.
    #[uniffi::constructor]
    pub fn hosted(secrets: Box<dyn VaultSecretStore>) -> Result<Arc<Self>, HostedError> {
        Ok(Arc::new(Self {
            setup: HostedSetup::hosted()?.with_secrets(engine_secrets(secrets)),
        }))
    }

    /// Against a named server — a self-hoster running in OIDC mode gets the
    /// same flow.
    #[uniffi::constructor]
    pub fn at(
        server_url: String,
        secrets: Box<dyn VaultSecretStore>,
    ) -> Result<Arc<Self>, HostedError> {
        Ok(Arc::new(Self {
            setup: HostedSetup::at(&server_url)?.with_secrets(engine_secrets(secrets)),
        }))
    }

    pub fn server_url(&self) -> String {
        self.setup.server_url().to_owned()
    }

    pub fn session(&self) -> Option<HostedSession> {
        self.setup.session().map(Into::into)
    }

    /// Starts a sign-in and answers with the URL to open in the auth sheet.
    /// `redirect_uri` is `hosted_redirect_uri(dev_build)`; `reauthenticate`
    /// makes the provider ask for credentials again, which deleting the
    /// account needs. The sign-in in progress is kept in the secret store, so
    /// the redirect can land in a later process.
    pub async fn begin_sign_in(
        self: Arc<Self>,
        redirect_uri: String,
        reauthenticate: bool,
    ) -> Result<String, HostedError> {
        off_caller(async move {
            Ok(self
                .setup
                .begin_sign_in(&redirect_uri, reauthenticate)
                .await?)
        })
        .await
    }

    /// Finishes the sign-in from the redirect the auth sheet returned to,
    /// and keeps the session. `device_name` is what the devices list shows.
    /// Call `connect_sync` again afterwards if sync was running.
    pub async fn complete_sign_in(
        self: Arc<Self>,
        callback_url: String,
        device_name: String,
    ) -> Result<HostedSession, HostedError> {
        off_caller(async move {
            Ok(self
                .setup
                .complete_sign_in(&callback_url, &device_name)
                .await?
                .into())
        })
        .await
    }

    /// Forgets the sign-in in progress: the auth sheet was dismissed.
    pub async fn cancel_sign_in(self: Arc<Self>) -> Result<(), HostedError> {
        off_caller(async move { Ok(self.setup.cancel_sign_in().await?) }).await
    }

    /// Stops every wait asked for so far, including one whose body has not
    /// started yet.
    pub fn cancel_wait(&self) {
        self.setup.cancel_wait();
    }

    /// The regions this deployment offers. Needs no session.
    pub async fn regions(self: Arc<Self>) -> Result<Vec<Region>, HostedError> {
        off_caller(async move {
            Ok(self
                .setup
                .regions()
                .await?
                .into_iter()
                .map(Into::into)
                .collect())
        })
        .await
    }

    pub async fn account(self: Arc<Self>) -> Result<Account, HostedError> {
        off_caller(async move { Ok(self.setup.account().await?.into()) }).await
    }

    /// Chooses the region, once. A region already chosen answers with the
    /// account as it is rather than an error.
    pub async fn choose_region(self: Arc<Self>, region_id: String) -> Result<Account, HostedError> {
        off_caller(async move { Ok(self.setup.choose_region(&region_id).await?.into()) }).await
    }

    /// Schedules the account's deletion. `ReauthenticationRequired` means:
    /// sign in again with `reauthenticate`, then call this again.
    pub async fn delete_account(self: Arc<Self>) -> Result<Account, HostedError> {
        off_caller(async move { Ok(self.setup.delete_account().await?.into()) }).await
    }

    pub async fn restore_account(self: Arc<Self>) -> Result<Account, HostedError> {
        off_caller(async move { Ok(self.setup.restore_account().await?.into()) }).await
    }

    /// Every device signed in to this account.
    pub async fn sessions(self: Arc<Self>) -> Result<Vec<DeviceSession>, HostedError> {
        off_caller(async move {
            Ok(self
                .setup
                .sessions()
                .await?
                .into_iter()
                .map(Into::into)
                .collect())
        })
        .await
    }

    /// Signs a device out; this device's own session signs this device out.
    pub async fn revoke_session(
        self: Arc<Self>,
        sync: Arc<SyncClient>,
        session_id: String,
    ) -> Result<RevokeOutcome, HostedError> {
        off_caller(async move {
            let (session, root) = sync.parts();
            Ok(self
                .setup
                .revoke_session(session, root, &session_id)
                .await?
                .into())
        })
        .await
    }

    pub async fn billing_status(self: Arc<Self>) -> Result<BillingStatus, HostedError> {
        off_caller(async move { Ok(self.setup.billing_status().await?.into()) }).await
    }

    /// The web checkout URL. `AlreadySubscribed` means there is nothing to
    /// buy. Follow it with `await_entitled`.
    pub async fn begin_checkout(self: Arc<Self>) -> Result<String, HostedError> {
        off_caller(async move { Ok(self.setup.begin_checkout().await?) }).await
    }

    /// The web provider's portal URL, minted per press. `ManagedByStore`
    /// means: open the store's own subscription screen.
    pub async fn billing_portal(self: Arc<Self>) -> Result<String, HostedError> {
        off_caller(async move { Ok(self.setup.billing_portal().await?) }).await
    }

    /// Hands the server a StoreKit 2 transaction's `jwsRepresentation`.
    /// Finish the transaction only after this succeeds.
    pub async fn submit_app_store_transaction(
        self: Arc<Self>,
        signed_transaction: String,
    ) -> Result<BillingStatus, HostedError> {
        off_caller(async move {
            Ok(self
                .setup
                .submit_app_store_transaction(&signed_transaction)
                .await?
                .into())
        })
        .await
    }

    /// Hands the server a Play purchase; the server acknowledges it.
    pub async fn submit_play_purchase(
        self: Arc<Self>,
        product_id: String,
        purchase_token: String,
    ) -> Result<BillingStatus, HostedError> {
        off_caller(async move {
            Ok(self
                .setup
                .submit_play_purchase(&product_id, &purchase_token)
                .await?
                .into())
        })
        .await
    }

    /// Which screen to show right now. Safe to call on a cold start, before
    /// anything else: a device that finished setup answers `Ready` and is
    /// never asked for a password again.
    pub async fn current_step(self: Arc<Self>) -> Result<SetupStep, HostedError> {
        off_caller(async move { Ok(self.setup.current_step().await?.into()) }).await
    }

    /// Creates the vault and answers with its recovery key, formatted for the
    /// save screen. **This is the only time it exists** — nothing here keeps a
    /// copy, and a second call is refused.
    pub async fn create_vault(
        self: Arc<Self>,
        vault_password: String,
    ) -> Result<String, HostedError> {
        off_caller(async move { Ok(self.setup.create_vault(&vault_password).await?) }).await
    }

    pub async fn unlock_with_vault_password(
        self: Arc<Self>,
        vault_password: String,
    ) -> Result<(), HostedError> {
        off_caller(async move {
            Ok(self
                .setup
                .unlock_with_vault_password(&vault_password)
                .await?)
        })
        .await
    }

    /// A mistyped character is reported as a typo without anything leaving the
    /// device.
    pub async fn unlock_with_recovery_key(
        self: Arc<Self>,
        typed: String,
    ) -> Result<(), HostedError> {
        off_caller(async move { Ok(self.setup.unlock_with_recovery_key(&typed).await?) }).await
    }

    /// Sets a new vault password, from the account card. Asks for no current
    /// secret: this device already holds the vault key, and a device paired by
    /// QR never knew the old password. The vault key itself does not change,
    /// so every other device carries on untouched.
    ///
    /// `VaultKeyChangedElsewhere` means another device re-wrapped in between;
    /// nothing was overwritten, and calling this again lands.
    pub async fn change_vault_password(
        self: Arc<Self>,
        new_password: String,
    ) -> Result<(), HostedError> {
        off_caller(async move { Ok(self.setup.change_vault_password(&new_password).await?) }).await
    }

    /// Issues a new recovery key and answers with it, for the same save screen
    /// the wizard uses. **The old key stops working**, and like `create_vault`
    /// nothing here keeps a copy of what it returns.
    pub async fn new_recovery_key(self: Arc<Self>) -> Result<String, HostedError> {
        off_caller(async move { Ok(self.setup.new_recovery_key().await?) }).await
    }

    /// Hands this device's hosted secrets to the sync engine, so cycles can
    /// run. The step after `ready`, whichever door got there, and the mirror
    /// image of `signOut`.
    ///
    /// Safe to call again: connecting an already-connected session rebuilds it
    /// from the same facts, which is what lets a shell call it whenever it
    /// notices an unlocked vault rather than only at the moment it became one.
    /// A device with no vault key is `VaultLocked` and one with no session is
    /// `NotSignedIn` — both mean the wizard is not finished, not that anything
    /// broke.
    pub async fn connect_sync(self: Arc<Self>, sync: Arc<SyncClient>) -> Result<(), HostedError> {
        off_caller(async move {
            let (session, root) = sync.parts();
            Ok(self.setup.connect_sync(session, root).await?)
        })
        .await
    }

    /// Whether this device has a hosted vault to resume, read from its secret
    /// store with **no request of any kind**. What a shell asks at a cold start
    /// before it is willing to spend a round trip — `currentStep` and
    /// `connectSync` both validate the saved token and resolve the collection
    /// over the network, so neither can answer this offline.
    pub async fn has_saved_vault(self: Arc<Self>) -> Result<bool, HostedError> {
        off_caller(async move { Ok(self.setup.has_saved_vault().await?) }).await
    }

    /// One action: revoke the session, forget both secrets, and demote this
    /// vault's sync state exactly as disconnect does. The notes stay.
    pub async fn sign_out(self: Arc<Self>, sync: Arc<SyncClient>) -> Result<(), HostedError> {
        off_caller(async move {
            let (session, root) = sync.parts();
            Ok(self.setup.sign_out(session, root).await?)
        })
        .await
    }

    /// The page that signs the sign-in browser out of the FUTO account, to
    /// open in the auth sheet after `sign_out`. `redirect_uri` is
    /// `hosted_return_uri(dev_build)`, which ends the sheet. Nothing about this
    /// device depends on it loading.
    pub fn signed_out_page(&self, redirect_uri: Option<String>) -> Result<String, HostedError> {
        Ok(self.setup.signed_out_page(redirect_uri.as_deref())?)
    }

    /// The FUTO account's management page for `sub` (`Account.sub`), to open
    /// in the auth sheet; its Done button goes to `redirect_uri`.
    pub fn account_page(
        &self,
        sub: String,
        redirect_uri: Option<String>,
    ) -> Result<String, HostedError> {
        Ok(self.setup.account_page(&sub, redirect_uri.as_deref())?)
    }

    /// Whether this device holds any part of a hosted vault (its key, the
    /// account it belongs to, a session or refresh token), read locally. The
    /// sign-in screen offers `forget_vault` only when it does.
    pub async fn holds_vault(self: Arc<Self>) -> Result<bool, HostedError> {
        off_caller(async move { Ok(self.setup.holds_vault().await?) }).await
    }

    /// "Forget this vault": the sign-out sequence for a device that may no
    /// longer be signed in — a revoked one, which keeps its vault key and so
    /// refuses a sign-in to any other account. Forgets every hosted secret
    /// and demotes this vault's sync state; the notes stay.
    pub async fn forget_vault(self: Arc<Self>, sync: Arc<SyncClient>) -> Result<(), HostedError> {
        off_caller(async move {
            let (session, root) = sync.parts();
            Ok(self.setup.forget_vault(session, root).await?)
        })
        .await
    }

    /// Opens a pairing and returns the code for this device to show as a QR.
    /// Called on the **new** device; follow it with `await_pairing`.
    ///
    /// The one-time keypair's private half stays inside the engine: nothing
    /// hands it to a shell, and it dies with the process.
    pub async fn begin_pairing(
        self: Arc<Self>,
        device_name: String,
    ) -> Result<PairingCode, HostedError> {
        off_caller(async move {
            let code = self.setup.begin_pairing(&device_name).await?;
            Ok(PairingCode {
                payload: code.payload,
                expires_at: code.expires_at,
            })
        })
        .await
    }

    /// Reads what the camera returned, on the **unlocked** device. Parsing
    /// only: nothing is sent, and no vault key is touched. Show the
    /// confirmation naming `device_name`, then call `confirm_pairing`.
    pub fn complete_pairing(&self, scanned: String) -> Result<Arc<PairingRequest>, HostedError> {
        Ok(Arc::new(PairingRequest(
            self.setup.complete_pairing(&scanned)?,
        )))
    }

    /// The confirm step: seals this device's vault key to the scanned code and
    /// posts it to the relay. The only call that sends a vault key anywhere.
    pub async fn confirm_pairing(
        self: Arc<Self>,
        request: Arc<PairingRequest>,
    ) -> Result<(), HostedError> {
        off_caller(async move { Ok(self.setup.confirm_pairing(&request.0).await?) }).await
    }

    /// Waits on the **new** device for the other one to answer, then keeps the
    /// key. `Paired` means the vault is unlocked and `current_step` answers
    /// `Ready`. `cancel_wait` ends it from the main thread.
    pub async fn await_pairing(self: Arc<Self>) -> Result<PairingOutcome, HostedError> {
        // Before `off_caller`: see its module doc.
        let request = self.setup.request_wait();
        off_caller(async move {
            Ok(match self.setup.await_pairing(request).await? {
                sync::PairingOutcome::Paired => PairingOutcome::Paired,
                sync::PairingOutcome::Cancelled => PairingOutcome::Cancelled,
            })
        })
        .await
    }

    /// Waits for the checkout to make the account entitled.
    pub async fn await_entitled(self: Arc<Self>) -> Result<EntitlementOutcome, HostedError> {
        // Before `off_caller`: see its module doc.
        let request = self.setup.request_wait();
        off_caller(async move {
            Ok(match self.setup.await_entitled(request).await? {
                sync::EntitlementOutcome::Entitled(status) => EntitlementOutcome::Entitled {
                    status: status.into(),
                },
                sync::EntitlementOutcome::Cancelled => EntitlementOutcome::Cancelled,
                sync::EntitlementOutcome::GaveUp(status) => EntitlementOutcome::GaveUp {
                    status: status.into(),
                },
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests;
