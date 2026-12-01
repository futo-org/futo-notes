//! The storage-token broker: the one thing that spends this vault's storage
//! refresh token.
//!
//! The regional hosted service keeps blobs in a storage service per region,
//! reached with a 24-hour **access token** that `POST /api/storage/token`
//! sells for the **refresh token** this device got at sign-in. The refresh
//! token rotates on every exchange, which is where the danger is:
//!
//! - **The replacement is kept before the access token is used.** A device
//!   that uses the access token and then dies before the replacement reaches
//!   its secret store holds a spent token; a device that keeps the replacement
//!   first, then dies, merely exchanges again.
//! - **A lost response is retried with the same token.** The server derives
//!   the replacement from the token presented, and answers a token whose
//!   replacement was never exchanged with that same replacement. So the token
//!   in the secret store is presented again, unchanged, until an answer lands.
//! - **One exchange at a time per vault.** Two exchanges racing would each
//!   keep a replacement, and the older one landing last would put a token the
//!   server already treats as reuse back in the store. Exchanges for one vault
//!   take one lock, and each re-reads the stored token under it.
//!
//! The access token itself stays in memory and is never written anywhere.
//!
//! Some refusals are about the account rather than one request: a pending
//! deletion, no region, a revoked sign-in. The broker latches the first one it
//! meets so the cycle can stop on it as the error it is, instead of recording
//! the same refusal against every note it tried to move.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::Deserialize;

use super::{parse_error_body, transport_error, Http, HttpClients, HttpError, REQUEST_TIMEOUT};
use crate::hosted::VaultSecrets;
use crate::sync::SyncErrorKind;

/// An access token is renewed this long before it expires, so a request that
/// starts just before the deadline does not reach storage just after it.
const RENEW_BEFORE_EXPIRY_MS: i64 = 5 * 60 * 1000;

/// Attempts at one exchange whose answer never arrived (no response, or a
/// `5xx`), each presenting the same stored token.
const EXCHANGE_ATTEMPTS: usize = 3;
const EXCHANGE_BACKOFF: Duration = Duration::from_millis(250);

/// A refusal that is about the account, not about the request that met it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AccountStop {
    /// `403 account_pending_deletion`: every sync route is closed until the
    /// account is restored. `purge_at` is the date the refusal carried.
    PendingDeletion { purge_at: Option<String> },
    /// `409 region_required`: the account has chosen no region.
    NoRegion,
    /// `401 refresh_token_reused` or `refresh_token_invalid`, or no refresh
    /// token at all: this device must sign in again.
    SessionRevoked,
}

impl AccountStop {
    /// Reads the stable `code`, never the message or the status alone.
    pub(crate) fn from_error(error: &HttpError) -> Option<Self> {
        match error.code.as_deref()? {
            "account_pending_deletion" => Some(Self::PendingDeletion {
                purge_at: error.purge_at.clone(),
            }),
            "region_required" => Some(Self::NoRegion),
            "refresh_token_reused" | "refresh_token_invalid" => Some(Self::SessionRevoked),
            _ => None,
        }
    }
}

impl From<AccountStop> for SyncErrorKind {
    fn from(stop: AccountStop) -> Self {
        match stop {
            AccountStop::PendingDeletion { purge_at } => Self::AccountPendingDeletion { purge_at },
            AccountStop::NoRegion => Self::NoRegion,
            AccountStop::SessionRevoked => Self::SessionRevoked,
        }
    }
}

/// One access token, and the storage service it is for.
#[derive(Clone)]
pub(crate) struct Grant {
    pub(crate) access_token: String,
    pub(crate) endpoint: String,
    /// Unix milliseconds; `None` when the server's date did not parse, which
    /// is then renewed only on a `401`.
    expires_at_ms: Option<i64>,
}

impl Grant {
    fn fresh(&self) -> bool {
        self.expires_at_ms
            .is_none_or(|expires| now_ms() + RENEW_BEFORE_EXPIRY_MS < expires)
    }
}

pub(crate) struct StorageBroker {
    /// The hosted API base, where `POST /api/storage/token` lives.
    api: String,
    clients: HttpClients,
    secrets: Arc<dyn VaultSecrets>,
    exchange: Arc<tokio::sync::Mutex<()>>,
    grant: Mutex<Option<Grant>>,
    stop: Mutex<Option<AccountStop>>,
    /// The access token storage last refused an upload with
    /// `403 write_not_allowed`: a read-only token, issued to an account with
    /// no subscription.
    read_only: Mutex<Option<String>>,
    /// Whether this cycle may still exchange once for a token that can
    /// write. A token's scope is fixed when it is issued, so an account that
    /// subscribed since needs a new one; one exchange a cycle finds out,
    /// without spending one per note on an account that is still lapsed.
    write_recheck: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for StorageBroker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageBroker")
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

impl StorageBroker {
    pub(crate) fn new(
        api: &str,
        clients: HttpClients,
        secrets: Arc<dyn VaultSecrets>,
        vault: &Path,
    ) -> Arc<Self> {
        Arc::new(Self {
            api: api.trim().trim_end_matches('/').to_owned(),
            clients,
            secrets,
            exchange: vault_exchange_lock(vault),
            grant: Mutex::new(None),
            stop: Mutex::new(None),
            read_only: Mutex::new(None),
            write_recheck: std::sync::atomic::AtomicBool::new(true),
        })
    }

    /// A usable access token: the one in memory while it is fresh, otherwise
    /// a new one from an exchange.
    pub(crate) async fn grant(&self) -> Result<Grant, HttpError> {
        if let Some(grant) = self.cached().filter(Grant::fresh) {
            return Ok(grant);
        }
        self.exchange(None).await
    }

    /// A new access token after storage refused `rejected` with a `401`. A
    /// concurrent request that already replaced it is not made to exchange a
    /// second time.
    pub(crate) async fn renew(&self, rejected: &Grant) -> Result<Grant, HttpError> {
        self.exchange(Some(&rejected.access_token)).await
    }

    /// The account-level refusal met since the last call, if any. Taking it
    /// clears it, so the next cycle asks the server again.
    pub(crate) fn take_stop(&self) -> Option<AccountStop> {
        self.stop
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Whether an account-level refusal is waiting to be taken.
    pub(crate) fn stopped(&self) -> bool {
        self.stop
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    pub(crate) fn latch(&self, stop: AccountStop) {
        self.stop
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(stop);
    }

    /// Notes an account-level refusal carried by any response this vault's
    /// storage traffic met, the API's claims included.
    pub(crate) fn note(&self, error: &HttpError) {
        if let Some(stop) = AccountStop::from_error(error) {
            self.latch(stop);
        }
    }

    fn cached(&self) -> Option<Grant> {
        self.grant
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn exchange(&self, rejected: Option<&str>) -> Result<Grant, HttpError> {
        let _one_at_a_time = self.exchange.lock().await;
        // Whoever held the lock before may already have done this exchange.
        if let Some(grant) = self.cached().filter(|grant| {
            grant.fresh() && rejected.is_none_or(|token| token != grant.access_token)
        }) {
            return Ok(grant);
        }

        let presented = self.stored_refresh_token().await?.ok_or_else(|| {
            self.latch(AccountStop::SessionRevoked);
            HttpError {
                purge_at: None,
                status: Some(401),
                code: Some("refresh_token_invalid".into()),
                message: "this device holds no storage refresh token; sign in again".into(),
            }
        })?;

        let mut attempt = 0;
        let issued = loop {
            match self.post_exchange(&presented).await {
                Ok(issued) => break issued,
                Err(error) if answer_was_lost(&error) && attempt + 1 < EXCHANGE_ATTEMPTS => {
                    attempt += 1;
                    tokio::time::sleep(EXCHANGE_BACKOFF * attempt as u32).await;
                }
                Err(error) => return Err(self.refused(&presented, error).await),
            }
        };

        // Kept before anything uses the access token. A failure here leaves
        // the presented token in the store and the access token unused, and
        // the next exchange presents the same token and gets the same
        // replacement back.
        if issued.refresh_token != presented {
            // Only over the token presented: a sign-in that stored a new
            // session's token meanwhile must not be overwritten with this
            // older chain's replacement. Its access token goes unused, and
            // the next exchange presents the new token.
            let (replacement, presented) = (issued.refresh_token.clone(), presented.clone());
            self.with_secrets(move |store| {
                let _writes = crate::hosted::secrets::secret_writes();
                match store.storage_refresh_token()? {
                    Some(stored) if stored == presented => {
                        store.set_storage_refresh_token(&replacement)
                    }
                    _ => Err("the stored storage token changed during the exchange".into()),
                }
            })
            .await
            .map_err(|message| HttpError {
                purge_at: None,
                status: None,
                code: None,
                message: format!("could not keep the rotated storage token: {message}"),
            })?;
        }
        let endpoint = issued.region.endpoint.trim_end_matches('/').to_owned();
        // Advisory only; the endpoint comes with every exchange.
        let kept = endpoint.clone();
        let _ = self
            .with_secrets(move |store| match store.region_endpoint()? {
                Some(current) if current == kept => Ok(()),
                _ => store.set_region_endpoint(&kept),
            })
            .await;

        let grant = Grant {
            access_token: issued.access_token,
            endpoint,
            expires_at_ms: parse_ms(&issued.expires_at),
        };
        *self.grant.lock().unwrap_or_else(PoisonError::into_inner) = Some(grant.clone());
        Ok(grant)
    }

    async fn post_exchange(&self, refresh_token: &str) -> Result<Issued, HttpError> {
        let http = self.http()?;
        let response = http
            .request_client
            .request(Method::POST, format!("{}/api/storage/token", self.api))
            .json(&serde_json::json!({ "refresh_token": refresh_token }))
            .send()
            .await
            .map_err(transport_error)?;
        let status = response.status();
        if !status.is_success() {
            let text = tokio::time::timeout(REQUEST_TIMEOUT, response.text())
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            return Err(parse_error_body(status.as_u16(), &text));
        }
        // A body that does not arrive whole is an answer that was lost, not a
        // refusal: the server may well have committed the rotation.
        response.json::<Issued>().await.map_err(|error| HttpError {
            purge_at: None,
            status: None,
            code: None,
            message: format!("storage token answer unreadable: {error}"),
        })
    }

    /// Turns a refusal of the exchange into what it means for this device.
    async fn refused(&self, presented: &str, error: HttpError) -> HttpError {
        let Some(stop) = AccountStop::from_error(&error) else {
            return error;
        };
        let revoked = stop == AccountStop::SessionRevoked;
        self.latch(stop);
        if revoked {
            // A token the server named reused or invalid never works again.
            // Forgetting it is what makes this device ask to sign in instead
            // of trying it at every start; the vault key and the checkpoint
            // stay. Under the exchange lock the stored token is the one just
            // presented, but compare anyway rather than delete a newer one.
            let presented = presented.to_owned();
            let _ = self
                .with_secrets(move |store| {
                    let _writes = crate::hosted::secrets::secret_writes();
                    match store.storage_refresh_token()? {
                        Some(stored) if stored == presented => store.delete_storage_refresh_token(),
                        _ => Ok(()),
                    }
                })
                .await;
        }
        error
    }

    async fn stored_refresh_token(&self) -> Result<Option<String>, HttpError> {
        self.with_secrets(|store| store.storage_refresh_token())
            .await
            .map_err(|message| HttpError {
                purge_at: None,
                status: None,
                code: None,
                message: format!("could not read the storage token: {message}"),
            })
    }

    async fn with_secrets<T, F>(&self, work: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&dyn VaultSecrets) -> Result<T, String> + Send + 'static,
    {
        let secrets = Arc::clone(&self.secrets);
        tokio::task::spawn_blocking(move || work(secrets.as_ref()))
            .await
            .map_err(|error| error.to_string())?
    }

    pub(super) fn http(&self) -> Result<Http, HttpError> {
        self.clients.for_base(&self.api)
    }

    pub(super) fn storage_http(&self, grant: &Grant) -> Result<Http, HttpError> {
        Ok(self
            .clients
            .for_base(&grant.endpoint)?
            .token(grant.access_token.clone()))
    }

    /// Sends a request to the region's storage service, renewing the access
    /// token once if storage answers `401`.
    pub(super) async fn send<F>(&self, build: F) -> Result<reqwest::Response, HttpError>
    where
        F: Fn(&Http) -> reqwest::RequestBuilder,
    {
        let grant = self.grant().await.inspect_err(|error| self.note(error))?;
        Ok(self.send_granted(grant, &build).await?.0)
    }

    /// Sends with `grant`, renewing it once on a `401`. Answers with the grant
    /// the response was actually for.
    pub(super) async fn send_granted<F>(
        &self,
        grant: Grant,
        build: &F,
    ) -> Result<(reqwest::Response, Grant), HttpError>
    where
        F: Fn(&Http) -> reqwest::RequestBuilder,
    {
        let response = build(&self.storage_http(&grant)?)
            .send()
            .await
            .map_err(transport_error)?;
        if response.status() != StatusCode::UNAUTHORIZED {
            return Ok((response, grant));
        }
        let grant = self
            .renew(&grant)
            .await
            .inspect_err(|error| self.note(error))?;
        let response = build(&self.storage_http(&grant)?)
            .send()
            .await
            .map_err(transport_error)?;
        Ok((response, grant))
    }
}

#[derive(Deserialize)]
struct Issued {
    access_token: String,
    expires_at: String,
    refresh_token: String,
    region: IssuedRegion,
}

#[derive(Deserialize)]
struct IssuedRegion {
    endpoint: String,
}

/// No answer, or the server failed before deciding: the rotation may or may
/// not have committed, and presenting the same token again is safe either way.
fn answer_was_lost(error: &HttpError) -> bool {
    error.status.is_none_or(|status| status >= 500)
}

fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

fn parse_ms(value: &str) -> Option<i64> {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|time| (time.unix_timestamp_nanos() / 1_000_000) as i64)
}

/// The exchange lock for one vault, shared by every broker built for it in
/// this process. Kept by weak reference, so a vault nothing syncs any more
/// holds nothing.
fn vault_exchange_lock(vault: &Path) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let key = std::fs::canonicalize(vault).unwrap_or_else(|_| vault.to_path_buf());
    let mut locks = LOCKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(tokio::sync::Mutex::new(()));
    locks.insert(key, Arc::downgrade(&lock));
    lock
}

mod writes;

#[cfg(test)]
#[path = "storage_token_tests.rs"]
mod tests;
