//! The agent-pairing routes of a self-hosted server: capability discovery,
//! invites, redemption, and the session list. Wire shapes only; what an
//! outcome means is `crate::pairing`'s.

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
}

#[derive(Deserialize)]
pub(crate) struct PairingCapability {
    pub version: u32,
}

#[derive(Deserialize)]
pub(crate) struct WireSession {
    pub id: String,
    pub kind: SessionKind,
    pub access: SessionAccess,
    #[serde(default)]
    pub device_name: Option<String>,
    pub created_at: String,
    pub last_used_at: String,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub current: bool,
}

impl From<WireSession> for AccessSession {
    fn from(wire: WireSession) -> Self {
        Self {
            id: wire.id,
            kind: wire.kind,
            access: wire.access,
            device_name: wire.device_name,
            created_at: wire.created_at,
            last_used_at: wire.last_used_at,
            ip: wire.ip,
            current: wire.current,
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

    /// `POST /api/invites`.
    pub(crate) async fn create_invite(
        &self,
        token: &str,
        access: PairingAccess,
        sealed_key: &str,
    ) -> Result<WireInvite, HttpError> {
        #[derive(Serialize)]
        struct Body<'a> {
            token: &'a str,
            access: PairingAccess,
            sealed_key: &'a str,
        }
        Ok(
            Self::json::<InviteBody>(self.request(Method::POST, "/api/invites").json(&Body {
                token,
                access,
                sealed_key,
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

    /// `GET /api/sessions`: live sessions, most recently used first.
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

    /// `DELETE /api/sessions/{id}`.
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
