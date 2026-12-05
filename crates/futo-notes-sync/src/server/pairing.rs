//! The agent-pairing routes, the same on a self-hosted and a hosted server:
//! capability discovery, invites, redemption, and the session list (which is
//! also the hosted account's devices list). Wire shapes only; what an outcome
//! means is `crate::pairing`'s.

use reqwest::Method;
use serde::{Deserialize, Serialize};

use super::hosted::urlencoding;
use super::{transport_error, Http, HttpError, PROBE_TIMEOUT};
use crate::pairing::{AccessSession, PairingAccess, SessionAccess, SessionKind};

/// The fields of `GET /` that pairing reads.
#[derive(Deserialize)]
pub(crate) struct ServerDocument {
    #[serde(default)]
    pub version: String,
    pub auth_mode: String,
    #[serde(default)]
    pub pairing: Option<PairingCapability>,
    /// `"regional"` on the hosted service: blobs live in the account's
    /// region, reached with a storage token. Absent on self-hosted.
    #[serde(default)]
    pub blob_storage: Option<String>,
}

impl ServerDocument {
    pub(crate) fn regional_blobs(&self) -> bool {
        self.blob_storage.as_deref() == Some("regional")
    }
}

#[derive(Deserialize)]
pub(crate) struct PairingCapability {
    pub version: u32,
}

/// One row of `GET /api/sessions`. A hosted server from before pairing sends
/// neither `kind` nor `access`: every session it lists is a device with full
/// access, which is what the defaults say.
#[derive(Deserialize)]
pub(crate) struct WireSession {
    pub id: String,
    #[serde(default = "device")]
    pub kind: SessionKind,
    #[serde(default = "full")]
    pub access: SessionAccess,
    #[serde(default)]
    pub device_name: Option<String>,
    pub created_at: String,
    pub last_used_at: String,
    #[serde(default)]
    pub expires_at: String,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub current: bool,
}

fn device() -> SessionKind {
    SessionKind::Device
}

fn full() -> SessionAccess {
    SessionAccess::Full
}

impl WireSession {
    /// The row a shell renders. Whether it may be removed is
    /// [`crate::pairing`]'s rule, decided by the session asking.
    pub(crate) fn into_session(self, hosted_login: bool) -> AccessSession {
        AccessSession {
            removable: crate::pairing::removable(self.kind, hosted_login),
            id: self.id,
            kind: self.kind,
            access: self.access,
            device_name: self.device_name,
            created_at: self.created_at,
            last_used_at: self.last_used_at,
            expires_at: self.expires_at,
            ip: self.ip,
            user_agent: self.user_agent,
            current: self.current,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct WireInvite {
    pub id: String,
    pub access: PairingAccess,
    pub created_at: String,
    pub expires_at: String,
    pub status: String,
    #[serde(default)]
    pub session: Option<WireSession>,
}

#[derive(Deserialize)]
pub(crate) struct Redeemed {
    pub token: String,
    pub user: RedeemedUser,
    pub collection_id: String,
    pub access: PairingAccess,
    pub sealed_key: String,
    /// Only from a server that keeps blobs in a region (hosted): what buys
    /// the agent storage access tokens, exactly as a hosted sign-in's.
    #[serde(default)]
    pub storage_refresh_token: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct RedeemedUser {
    pub id: String,
}

#[derive(Deserialize)]
struct InviteBody {
    invite: WireInvite,
}

impl Http {
    /// `GET /`, the whole document pairing needs.
    pub(crate) async fn server_document(&self) -> Result<ServerDocument, HttpError> {
        Self::json(self.request(Method::GET, "/").timeout(PROBE_TIMEOUT)).await
    }

    /// `POST /api/invites`. `collection_id` names the collection whose key
    /// `sealed_key` holds, so the agent is bound to that vault and not to
    /// whichever one the server would pick.
    pub(crate) async fn create_invite(
        &self,
        token: &str,
        access: PairingAccess,
        sealed_key: &str,
        collection_id: &str,
    ) -> Result<WireInvite, HttpError> {
        #[derive(Serialize)]
        struct Body<'a> {
            token: &'a str,
            access: PairingAccess,
            sealed_key: &'a str,
            collection_id: &'a str,
        }
        Ok(
            Self::json::<InviteBody>(self.request(Method::POST, "/api/invites").json(&Body {
                token,
                access,
                sealed_key,
                collection_id,
            }))
            .await?
            .invite,
        )
    }

    /// `GET /api/invites/{id}`, in any status.
    pub(crate) async fn invite(&self, id: &str) -> Result<WireInvite, HttpError> {
        Ok(Self::json::<InviteBody>(
            self.request(Method::GET, &format!("/api/invites/{}", urlencoding(id))),
        )
        .await?
        .invite)
    }

    /// `GET /api/invites`: pending invites only, newest first.
    pub(crate) async fn pending_invites(&self) -> Result<Vec<WireInvite>, HttpError> {
        #[derive(Deserialize)]
        struct Body {
            invites: Vec<WireInvite>,
        }
        Ok(
            Self::json::<Body>(self.request(Method::GET, "/api/invites"))
                .await?
                .invites,
        )
    }

    /// `DELETE /api/invites/{id}`.
    pub(crate) async fn cancel_invite(&self, id: &str) -> Result<(), HttpError> {
        Self::empty(self.request(Method::DELETE, &format!("/api/invites/{}", urlencoding(id))))
            .await
    }

    /// `POST /api/invites/redeem`, public: the token is the credential.
    pub(crate) async fn redeem_invite(
        &self,
        token: &str,
        device_name: &str,
    ) -> Result<Redeemed, HttpError> {
        Self::json(
            self.request(Method::POST, "/api/invites/redeem")
                .json(&serde_json::json!({"token": token, "device_name": device_name})),
        )
        .await
    }

    /// `GET /api/sessions`: live sessions, most recently used first. One
    /// shape on both server kinds; on hosted it is the account's devices
    /// list too.
    pub(crate) async fn sessions(&self) -> Result<Vec<WireSession>, HttpError> {
        #[derive(Deserialize)]
        struct Body {
            sessions: Vec<WireSession>,
        }
        Ok(
            Self::json::<Body>(self.request(Method::GET, "/api/sessions"))
                .await?
                .sessions,
        )
    }

    /// `DELETE /api/sessions/{id}`. On hosted it revokes that session's
    /// storage refresh token with it.
    pub(crate) async fn delete_session(&self, id: &str) -> Result<(), HttpError> {
        Self::empty(self.request(
            Method::DELETE,
            &format!("/api/sessions/{}", urlencoding(id)),
        ))
        .await
    }

    async fn empty(request: reqwest::RequestBuilder) -> Result<(), HttpError> {
        let response = request.send().await.map_err(transport_error)?;
        if !response.status().is_success() {
            return Err(Self::response_error(response).await);
        }
        Ok(())
    }
}
