//! The account: its storage region, its scheduled deletion, and the devices
//! and agents signed in to it.
//!
//! Region and deletion are the two account facts the setup step reads
//! ([`HostedSetup::current_step`]); the rest is what an account screen shows.
//! Every call here answers while a deletion is pending — that is the point of
//! restore — which is why the saved session is checked with
//! `GET /api/account` and not the sync contract's `GET /api/auth`.

use std::path::Path;

use super::{HostedError, HostedSetup};
use crate::pairing::AccessSession;
use crate::server::hosted_error;
use crate::session::SyncSession;

/// Timed requests per region when choosing one; the first is not counted.
const ROUND_TRIPS: usize = 4;

/// A storage region the account can live in. The choice is permanent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The region's storage service. The engine reads it from each storage
    /// token exchange; it is here for display.
    pub endpoint: String,
}

/// A scheduled deletion. Restorable until `purge_at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountDeletion {
    /// RFC 3339.
    pub requested_at: String,
    /// RFC 3339: when the purge may begin, 30 days after `requested_at`.
    pub purge_at: String,
}

/// What the account stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountUsage {
    pub collections: u64,
    pub blobs: u64,
    pub stored_bytes: u64,
}

/// `GET /api/account`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub user_id: String,
    /// The account's subject at the identity provider (OIDC `sub`): what the
    /// account page ([`HostedSetup::account_page`]) checks the browser is
    /// signed in as. Empty from a server too old to send it.
    pub sub: String,
    pub email: String,
    pub name: String,
    /// `None` until a region is chosen.
    pub region: Option<Region>,
    /// `None` unless a deletion is pending.
    pub deletion: Option<AccountDeletion>,
    pub usage: AccountUsage,
}

/// How revoking a device ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeOutcome {
    /// Another device is signed out.
    Revoked,
    /// It was this device: it is now signed out exactly as
    /// [`HostedSetup::sign_out`] signs out — secrets forgotten, sync state
    /// demoted, notes kept.
    SignedOut,
}

impl HostedSetup {
    /// The regions this deployment offers, in its own order. Needs no
    /// session.
    pub async fn regions(&self) -> Result<Vec<Region>, HostedError> {
        self.http()?.regions().await
    }

    /// The signed-in account.
    pub async fn account(&self) -> Result<Account, HostedError> {
        self.authorized().await?.account().await
    }

    /// Chooses the account's region, once and for good. A region already
    /// chosen — by another device, or by this one before an answer was lost —
    /// is not a failure: the account is read again and returned with the
    /// region it actually has, which may not be `region_id`.
    pub async fn choose_region(&self, region_id: &str) -> Result<Account, HostedError> {
        let http = self.authorized().await?;
        match http.choose_region(region_id).await? {
            Some(account) => Ok(account),
            None => http.account().await,
        }
    }

    /// Chooses the account's region for the user: the one whose storage
    /// service this device reaches fastest. Each region is timed
    /// [`ROUND_TRIPS`] times; the first trip pays for DNS, TCP and TLS and
    /// is not counted, and the best of the rest is. A region that does not
    /// answer is left out; when none answers, the deployment's first region
    /// is chosen. As with [`HostedSetup::choose_region`], a region already
    /// chosen elsewhere wins.
    pub(crate) async fn choose_closest_region(&self) -> Result<Account, HostedError> {
        let regions = self.regions().await?;
        let Some(first) = regions.first() else {
            return Err(HostedError::Server(
                "the server offers no storage region".to_owned(),
            ));
        };
        let mut closest = (first.id.as_str(), std::time::Duration::MAX);
        for region in &regions {
            if let Some(best) = self.best_round_trip(&region.endpoint).await {
                if best < closest.1 {
                    closest = (region.id.as_str(), best);
                }
            }
        }
        self.choose_region(closest.0).await
    }

    /// The best of [`ROUND_TRIPS`] timed requests to `endpoint`, the first
    /// left out; `None` as soon as one goes unanswered.
    async fn best_round_trip(&self, endpoint: &str) -> Option<std::time::Duration> {
        let storage = self.clients.for_base(endpoint).ok()?;
        let mut best = None;
        for trip in 0..ROUND_TRIPS {
            let took = storage.round_trip().await?;
            if trip > 0 {
                best = Some(best.map_or(took, |best: std::time::Duration| best.min(took)));
            }
        }
        best
    }

    /// Schedules the account's deletion: the purge begins 30 days later
    /// unless [`HostedSetup::restore_account`] cancels it, and every other
    /// device is signed out now.
    ///
    /// Needs a sign-in from the last ten minutes. Otherwise this is
    /// [`HostedError::ReauthenticationRequired`]: run
    /// [`HostedSetup::begin_sign_in`] with `reauthenticate`, complete it, and
    /// call this again.
    pub async fn delete_account(&self) -> Result<Account, HostedError> {
        self.authorized().await?.delete_account().await
    }

    /// Cancels a scheduled deletion. Restoring an account with none pending
    /// changes nothing, so a retry after a lost answer is safe. Past the grace
    /// period it is [`HostedError::PurgeStarted`].
    pub async fn restore_account(&self) -> Result<Account, HostedError> {
        self.authorized().await?.restore_account().await
    }

    /// Every device and agent signed in to this account, this one included:
    /// the rows of Devices & access, without its invites. A shell renders
    /// [`SyncSession::access_list`]; this is for a setup not yet connected.
    pub async fn sessions(&self) -> Result<Vec<AccessSession>, HostedError> {
        Ok(self
            .authorized()
            .await?
            .sessions()
            .await
            .map_err(hosted_error)?
            .into_iter()
            .map(|session| session.into_session(true))
            .collect())
    }

    /// Removes a device or an agent from Devices & access on the hosted
    /// service: every row there is `removable`. When `session_id` is this
    /// device's own session, this device is signed out the way
    /// [`HostedSetup::sign_out`] does it, so it is never left holding secrets
    /// the server no longer honours. A session already gone is
    /// [`HostedError::SessionNotFound`].
    pub async fn revoke_session(
        &self,
        sync: &SyncSession,
        root: &Path,
        session_id: &str,
    ) -> Result<RevokeOutcome, HostedError> {
        let http = self.authorized().await?;
        // Which session is this device's is the server's to say: the list is
        // read rather than a cached answer trusted.
        let own = http
            .sessions()
            .await
            .map_err(hosted_error)?
            .into_iter()
            .any(|session| session.current && session.id == session_id);
        // The server revokes the session's storage refresh token with it.
        match http.delete_session(session_id).await {
            Err(error) if error.is(404) => return Err(HostedError::SessionNotFound),
            other => other.map_err(hosted_error)?,
        }
        if !own {
            return Ok(RevokeOutcome::Revoked);
        }
        self.sign_out(sync, root).await?;
        Ok(RevokeOutcome::SignedOut)
    }
}
