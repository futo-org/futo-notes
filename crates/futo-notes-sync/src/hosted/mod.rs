//! Hosted sync setup: sign in with FUTO, choose a region, subscribe, and the
//! three vault doors.
//!
//! [`HostedSetup`] owns the whole sequence. A shell calls the steps this type
//! hands out and does only what Rust cannot: open a URL in a browser or auth
//! sheet, hand back the redirect it returns to, and run a store purchase sheet.
//! There is no ordering rule for three shells to each remember.
//!
//! The wire this drives is the hosted API's own contract
//! (`docs/openapi-hosted.yaml` in futo-notes-server): OIDC sign-in with PKCE
//! (`GET /api/auth/oidc/start`, `POST /api/auth/oidc/token`), the account and
//! its region, devices and deletion, billing on the web and in the stores, and
//! the account-scoped pairing relay.

mod account;
mod address;
mod billing;
mod capability;
mod error;
mod pages;
mod pairing;
mod poll;
pub(crate) mod secrets;
mod sign_in;
#[cfg(test)]
mod tests;
mod vault;

use std::sync::Mutex;

use tokio::sync::watch;

use crate::server::{Http, HttpClients, HttpError};

pub use account::{Account, AccountDeletion, AccountUsage, DeviceSession, Region, RevokeOutcome};
pub use address::{hosted_server, HOSTED_SERVER};
pub use billing::{
    hosted_portal_surface, hosted_purchase_surface, BillingRails, BillingSource, BillingStatus,
    EntitlementOutcome, HostedDistribution, HostedPortalSurface, HostedPurchaseSurface,
    HOSTED_SUBSCRIPTION_PRODUCT_ID,
};
pub use capability::{probe_sign_in_flow, SignInFlow};
pub use error::HostedError;
pub use pages::app_return_uri;
pub use pairing::{PairingCode, PairingOutcome, PairingRequest};
pub use poll::PollSchedule;
pub use secrets::VaultSecrets;
pub use sign_in::{
    app_redirect_uri, loopback_redirect_uri, DEV_REDIRECT_SCHEME, RELEASE_REDIRECT_SCHEME,
};
pub use vault::{SetupStep, MIN_VAULT_PASSWORD_CHARS};

/// Who is signed in, and the token that proves it.
///
/// The token slides: it expires 90 days after the session's last
/// authenticated request, so a device that syncs at least that often never
/// visits a browser again.
#[derive(Clone, PartialEq, Eq)]
pub struct HostedSession {
    pub user_id: String,
    pub email: String,
    pub name: String,
    pub token: String,
}

/// The token is a credential; it never reaches a log through `{:?}`.
impl std::fmt::Debug for HostedSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostedSession")
            .field("user_id", &self.user_id)
            .field("email", &self.email)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// One wait, as asked for: the number of cancels seen at that moment.
///
/// Any later [`HostedSetup::cancel_wait`] ends the wait, even one that lands
/// before its first poll, while a cancel from before the ask ends nothing.
/// Take it in the shell's own call, before the wait is handed to another task:
/// taken inside that task, it already counts a cancel that beat the task
/// there (issue #279).
#[derive(Debug)]
pub struct WaitRequest(u64);

/// How a wait ended, before it is named in the caller's own words.
pub(in crate::hosted) enum Waited<T> {
    Got(T),
    Cancelled,
    GaveUp,
}

/// The hosted setup sequence, from the first tap to a subscribed account.
///
/// One instance holds one attempt's session. Steps are safe to call again:
/// beginning a sign-in again replaces the one in progress, and reading the
/// account or billing changes nothing on the server.
pub struct HostedSetup {
    server_url: String,
    /// Built once and cloned per call, so every step shares one connection
    /// pool instead of opening a socket per poll.
    clients: HttpClients,
    session: Mutex<Option<HostedSession>>,
    /// This account's one collection, once resolved. Cached because every
    /// vault step needs it and claiming it is idempotent, not because the
    /// wizard remembers anything: it is re-resolved by a fresh setup.
    collection_id: Mutex<Option<String>>,
    /// Where this device keeps the vault key, the session and storage refresh
    /// tokens, and a sign-in in progress. Absent on a setup built only to
    /// probe or list regions.
    secrets: Option<std::sync::Arc<dyn VaultSecrets>>,
    /// The vault's key material as this device last saw it, holding the
    /// revision token that read came with. A re-wrap is guarded by the
    /// revision the *person* was looking at when they pressed the button —
    /// re-reading at the moment of the write instead would quietly overwrite a
    /// change another device made while they were typing.
    key_material: Mutex<Option<futo_notes_core::e2ee::KeyMaterial>>,

    /// The pairing this device is showing a code for, if any: its one-time
    /// keypair and the relay id. In memory only, for the few minutes a code
    /// lives — the private half never reaches disk, a shell, or a log.
    pairing: Mutex<Option<pairing::PendingPairing>>,
    entitlement_schedule: PollSchedule,
    /// How many times `cancel_wait` has been called. A watch rather than a
    /// notification, so a cancel that lands while nothing is listening — before
    /// the first poll, or during one — is still there to be read.
    cancels: watch::Sender<u64>,
}

impl HostedSetup {
    /// Against the FUTO hosted service. The address is compiled in; see
    /// [`hosted_server`].
    pub fn hosted() -> Result<Self, HostedError> {
        Self::at(&hosted_server())
    }

    /// Against a named server: a staging or test deployment of the hosted
    /// service. An address that is not a usable http(s) URL fails here,
    /// before any request, as [`HostedError::Network`].
    pub fn at(server: &str) -> Result<Self, HostedError> {
        Self::over(server, HttpClients::new())
    }

    fn over(server: &str, clients: Result<HttpClients, HttpError>) -> Result<Self, HostedError> {
        let clients = clients
            .and_then(|clients| clients.for_base(server).map(|_| clients))
            .map_err(|error| HostedError::Network(error.message))?;
        Ok(Self {
            server_url: server.trim().trim_end_matches('/').to_owned(),
            clients,
            session: Mutex::new(None),
            collection_id: Mutex::new(None),
            key_material: Mutex::new(None),
            secrets: None,
            pairing: Mutex::new(None),
            entitlement_schedule: PollSchedule::ENTITLEMENT,
            cancels: watch::Sender::new(0),
        })
    }

    /// Replaces the entitlement wait's schedule. Exists for tests, which
    /// drive the real wait against a real server and cannot spend five
    /// minutes doing it; the shipped schedule is [`PollSchedule::ENTITLEMENT`].
    pub fn with_entitlement_schedule(mut self, schedule: PollSchedule) -> Self {
        self.entitlement_schedule = schedule;
        self
    }

    pub fn server_url(&self) -> &str {
        &self.server_url
    }

    /// The session this setup is holding, once sign-in has produced one.
    pub fn session(&self) -> Option<HostedSession> {
        self.session.lock().expect("hosted session lock").clone()
    }

    /// Asks for the next wait. Pass it to `await_entitled` or
    /// `await_pairing`; see [`WaitRequest`] for where to take it.
    pub fn request_wait(&self) -> WaitRequest {
        WaitRequest(*self.cancels.borrow())
    }

    /// Stops every wait requested so far, promptly — including one whose first
    /// poll has not run yet. Safe to call when nothing is waiting: a wait
    /// requested after this does not count it.
    pub fn cancel_wait(&self) {
        self.cancels.send_modify(|cancels| *cancels += 1);
    }

    /// The HTTP client carrying this setup's session token, adopting the one
    /// this device saved when the attempt has none of its own. Every step
    /// that needs a session goes through here, which is why a cold start
    /// resumes without a prompt rather than only [`HostedSetup::current_step`]
    /// knowing how to.
    pub(crate) async fn authorized(&self) -> Result<Http, HostedError> {
        let token = self
            .restored_session()
            .await?
            .map(|session| session.token)
            .ok_or(HostedError::NotSignedIn)?;
        Ok(self.http()?.token(token))
    }

    pub(in crate::hosted) fn http(&self) -> Result<Http, HostedError> {
        self.clients
            .for_base(&self.server_url)
            .map_err(|error| HostedError::Network(error.message))
    }

    /// Runs `step` until it answers, the app cancels, or the schedule runs
    /// out. `step` returns `None` to mean "still waiting".
    pub(in crate::hosted) async fn wait<T, F, Fut>(
        &self,
        request: WaitRequest,
        schedule: PollSchedule,
        step: F,
    ) -> Result<Waited<T>, HostedError>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<Option<T>, HostedError>>,
    {
        let mut cancels = self.cancels.subscribe();
        let deadline = std::time::Instant::now() + schedule.give_up_after;
        let mut interval = schedule.first;
        loop {
            if *cancels.borrow() > request.0 {
                return Ok(Waited::Cancelled);
            }
            if let Some(value) = step().await? {
                return Ok(Waited::Got(value));
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return Ok(Waited::GaveUp);
            }
            let nap = interval.min(deadline - now);
            tokio::select! {
                _ = tokio::time::sleep(nap) => {}
                // The sender lives in `self`, so this cannot see it closed.
                _ = cancels.wait_for(|&cancels| cancels > request.0) => {
                    return Ok(Waited::Cancelled)
                }
            }
            interval = schedule.next(interval);
        }
    }
}
