//! The account: its storage region, its scheduled deletion, and the devices
//! signed in to it.
//!
//! Region and deletion are the two account facts the setup step reads
//! ([`HostedSetup::current_step`]); the rest is what an account screen shows.
//! Every call here answers while a deletion is pending — that is the point of
//! restore — which is why the saved session is checked with
//! `GET /api/account` and not the sync contract's `GET /api/auth`.

use std::path::Path;

use super::{HostedError, HostedSetup};
use crate::session::SyncSession;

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

/// One signed-in device, as the devices list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSession {
    pub id: String,
    /// RFC 3339, as are the next two.
    pub created_at: String,
    pub last_used_at: String,
    /// 90 days after `last_used_at`: sessions slide with use.
    pub expires_at: String,
    /// The User-Agent that signed in; may be empty.
    pub user_agent: String,
    /// The name the app signed in with; `None` when it gave none, in which
    /// case show `user_agent`.
    pub device_name: Option<String>,
    /// Whether this is the session of the device asking.
    pub current: bool,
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

    /// Every device signed in to this account, this one included.
    pub async fn sessions(&self) -> Result<Vec<DeviceSession>, HostedError> {
        self.authorized().await?.sessions().await
    }

    /// Signs a device out. When `session_id` is this device's own session,
    /// this device is signed out the way [`HostedSetup::sign_out`] does it, so
    /// it is never left holding secrets the server no longer honours.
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
            .await?
            .into_iter()
            .any(|session| session.current && session.id == session_id);
        http.revoke_session(session_id).await?;
        if !own {
            return Ok(RevokeOutcome::Revoked);
        }
        self.sign_out(sync, root).await?;
        Ok(RevokeOutcome::SignedOut)
    }
}
