//! The hosted service's own routes: capability discovery, the OIDC code swap,
//! the account, billing, and the pairing relay. Its sessions list is the
//! shared one in `server::pairing`.
//!
//! These carry their own error type rather than [`HttpError`], because a
//! hosted client has to tell apart refusals that share a status: a `409` is a
//! region already chosen, a purge already started, a subscription that would
//! be paid twice, or a store subscription that belongs to someone else. The
//! hosted routes answer `{statusCode, code, message, requestId}`; the stable
//! `code` is what this branches on, with the status, and never `message`
//! (`docs/openapi-hosted.yaml` in futo-notes-server, "Two error shapes").

use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

use super::{transport_error, Http, HttpError, PROBE_TIMEOUT};
use crate::hosted::{
    Account, AccountDeletion, AccountUsage, BillingRails, BillingSource, BillingStatus,
    HostedError, Region,
};

/// The fields of the capability document that decide how to log in and
/// where blobs go.
pub(crate) struct Capabilities {
    pub auth_mode: String,
    pub billing: bool,
    /// `true` for `blob_storage: "regional"`: blobs live in the account's
    /// region, never on this API. Absent on self-hosted.
    pub regional_blobs: bool,
}

/// Both refusal shapes a hosted client meets: the hosted routes' `message`,
/// and the sync routes' `error` (which the pending-deletion `403` keeps on
/// every route, `purge_at` included).
#[derive(Deserialize)]
struct ErrorBody {
    code: Option<String>,
    message: Option<String>,
    error: Option<String>,
    purge_at: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UserBody {
    pub(crate) id: String,
    pub(crate) email: String,
    #[serde(default)]
    pub(crate) name: String,
}

/// What `POST /api/auth/oidc/token` hands a signed-in app.
#[derive(Deserialize)]
pub(crate) struct SignedIn {
    pub(crate) token: String,
    pub(crate) storage_refresh_token: String,
    pub(crate) user: UserBody,
}

async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, HostedError> {
    request
        .send()
        .await
        .map_err(|error| HostedError::Network(transport_error(error).message))
}

/// A refusal's status and stable code, read once.
struct Refusal {
    status: u16,
    code: Option<String>,
    message: String,
    purge_at: Option<String>,
}

impl Refusal {
    async fn read(response: reqwest::Response) -> Self {
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        let body = serde_json::from_str::<ErrorBody>(&text).ok();
        let code = body
            .as_ref()
            .and_then(|body| body.code.clone())
            .filter(|code| !code.is_empty());
        let purge_at = body.as_ref().and_then(|body| body.purge_at.clone());
        let message = body
            .and_then(|body| body.message.or(body.error))
            .filter(|message| !message.is_empty())
            .unwrap_or_else(|| format!("HTTP {status}"));
        Self {
            status,
            code,
            message,
            purge_at,
        }
    }

    fn is(&self, status: u16, code: &str) -> bool {
        self.status == status && self.code.as_deref() == Some(code)
    }

    /// The variant a shell acts on. Status first, then the code the status
    /// leaves ambiguous.
    fn into_error(self) -> HostedError {
        let code = self.code.as_deref();
        match (self.status, code) {
            // A hosted route is reached with a bearer token and nothing else,
            // so a 401 can only mean the token is no longer good, whether or
            // not this server named the code. A trip to the browser, never a
            // vault reset.
            (401, _) | (_, Some("invalid_session")) => HostedError::SignInAgain,
            (403, Some("account_pending_deletion")) => HostedError::AccountPendingDeletion {
                purge_at: self.purge_at,
            },
            (403, Some("reauthentication_required")) => HostedError::ReauthenticationRequired,
            // Every hosted write is entitlement-gated, and the one this client
            // makes before a person has notes is the vault key.
            (402, _) => HostedError::NotEntitled,
            (409, Some("region_required")) => HostedError::NoRegion,
            (409, Some("purge_started")) => HostedError::PurgeStarted,
            (409, Some("already_subscribed")) => HostedError::AlreadySubscribed,
            (409, Some("managed_by_store")) => HostedError::ManagedByStore,
            (409, Some("store_subscription_owned_elsewhere")) => {
                HostedError::StoreSubscriptionOwnedElsewhere
            }
            (400, Some("invalid_purchase")) => HostedError::InvalidPurchase,
            (400, Some("invalid_code" | "code_verifier_mismatch")) => HostedError::SignInExpired,
            (503, Some("billing_unavailable")) => HostedError::BillingUnavailable,
            (404, _) => HostedError::NotHosted(self.message),
            (status, _) => HostedError::Server(format!("HTTP {status}: {}", self.message)),
        }
    }
}

async fn refusal(response: reqwest::Response) -> HostedError {
    Refusal::read(response).await.into_error()
}

async fn json<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> Result<T, HostedError> {
    let response = send(request).await?;
    if !response.status().is_success() {
        return Err(refusal(response).await);
    }
    response
        .json()
        .await
        .map_err(|error| HostedError::Server(transport_error(error).message))
}

impl Http {
    /// `GET /` — how to drive login on this deployment, and whether it sells
    /// subscriptions.
    pub(crate) async fn capabilities(&self) -> Result<Capabilities, HttpError> {
        #[derive(Deserialize)]
        struct Body {
            auth_mode: String,
            #[serde(default)]
            billing: bool,
            #[serde(default)]
            blob_storage: Option<String>,
        }
        let body =
            Self::json::<Body>(self.request(Method::GET, "/").timeout(PROBE_TIMEOUT)).await?;
        Ok(Capabilities {
            auth_mode: body.auth_mode,
            billing: body.billing,
            regional_blobs: body.blob_storage.as_deref() == Some("regional"),
        })
    }

    /// `POST /api/auth/oidc/token` — swaps the redirect's one-time code and
    /// this device's PKCE verifier for the session. Takes no credentials: the
    /// code and the verifier are them.
    pub(crate) async fn redeem_sign_in_code(
        &self,
        code: &str,
        verifier: &str,
        device_name: Option<&str>,
    ) -> Result<SignedIn, HostedError> {
        let mut body = json!({ "code": code, "code_verifier": verifier });
        if let Some(name) = device_name {
            body["device_name"] = json!(name);
        }
        json(
            self.request(Method::POST, "/api/auth/oidc/token")
                .json(&body),
        )
        .await
    }
}

/// Turns the engine's own transport failure into the hosted vocabulary, for
/// the routes the hosted flow shares with password mode: claiming the
/// collection, and reading and writing the vault key material. Those are one
/// implementation used by both modes — only what a refusal *means* differs,
/// which is what this says.
pub(crate) fn hosted_error(error: HttpError) -> HostedError {
    if error.has_code("account_pending_deletion") {
        return HostedError::AccountPendingDeletion {
            purge_at: error.purge_at,
        };
    }
    match error.status {
        Some(401) => HostedError::SignInAgain,
        // Writing the vault key is entitlement-gated; this is the refusal a
        // fresh account meets before it has subscribed.
        Some(402) => HostedError::NotEntitled,
        Some(404) => HostedError::NotHosted(error.message),
        Some(status) => HostedError::Server(format!("HTTP {status}: {}", error.message)),
        // No status at all is a transport failure: nothing reached the server.
        None => HostedError::Network(error.message),
    }
}

impl Http {
    /// `POST /api/auth/logout` — destroys this session server-side, and the
    /// storage refresh token bound to it. It answers `204`, so there is no
    /// body to read.
    pub(crate) async fn logout(&self) -> Result<(), HostedError> {
        let response = send(
            self.request(Method::POST, "/api/auth/logout")
                .timeout(PROBE_TIMEOUT),
        )
        .await?;
        if response.status().is_success() {
            return Ok(());
        }
        Err(refusal(response).await)
    }
}

/// Ids reach us as strings a caller could have mangled; percent-encode
/// anything that is not already safe in a path segment rather than splicing
/// it in raw.
pub(super) fn urlencoding(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

mod account;
mod billing;
mod pairing;
#[cfg(test)]
mod tests;

pub(crate) use pairing::PairingPoll;
