//! Agent pairing v1 on a self-hosted server.
//!
//! A connected device creates an invite: a one-time link whose fragment holds
//! the secret that unwraps the vault key it uploads with the invite. Creating
//! it is the approval. Whoever redeems the link (an agent running the CLI)
//! gets its own session, read-only or read/write, and the vault key — never
//! the password. The person sees and removes agents in Devices & access.
//!
//! Every rule lives here; shells only render. The crypto is
//! `futo_notes_core::e2ee::invite`.

use std::sync::RwLock;

use futo_notes_core::e2ee::{
    invite_link, open_invite_vault_key, parse_invite_link, seal_invite_vault_key, InviteKeys,
};
use serde::{Deserialize, Serialize};

use crate::server::pairing::{ServerDocument, WireInvite};
use crate::server::{Http, HttpClients, HttpError};
use crate::session::{connect, HostedCredentials, SyncSession};
use crate::sync::SyncErrorKind;

#[cfg(test)]
mod tests;

/// Where an agent (or a person) learns to install the CLI; the invite prompt
/// links it.
pub const CLI_INFO_URL: &str = "https://gitlab.futo.org/futo-notes/futo-notes/-/tree/main/apps/cli";
/// How to update a self-hosted server.
pub const SERVER_UPDATE_URL: &str = "https://gitlab.futo.org/futo-notes/futo-notes-server#updating";
/// How long an unused invite lives. The server decides; this is what the
/// shells print.
pub const INVITE_MINUTES: u32 = 30;

/// The pairing protocol version this client speaks.
const PAIRING_VERSION: u32 = 1;
/// The server's limit on a device name or a device id.
const DEVICE_FIELD_MAX_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PairingAccess {
    Read,
    Write,
}

impl PairingAccess {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    Device,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionAccess {
    Full,
    Read,
    Write,
}

/// A freshly created invite. `link` carries the secret: show it to the person
/// once, never log it.
#[derive(Clone, PartialEq, Eq)]
pub struct Invite {
    pub id: String,
    pub link: String,
    pub access: PairingAccess,
    pub created_at: String,
    pub expires_at: String,
}

impl std::fmt::Debug for Invite {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Invite")
            .field("id", &self.id)
            .field("link", &"<redacted>")
            .field("access", &self.access)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InviteStatus {
    Pending,
    /// Redeemed. `session` is the session it created, while that still exists.
    Used {
        session: Option<AccessSession>,
    },
    Cancelled,
    Expired,
}

/// One live session on the account: a device that logged in, or an agent
/// that redeemed an invite. Times are RFC 3339 UTC, verbatim from the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessSession {
    pub id: String,
    pub kind: SessionKind,
    pub access: SessionAccess,
    pub device_name: Option<String>,
    pub created_at: String,
    pub last_used_at: String,
    /// The address the server saw, not something the client claimed.
    pub ip: Option<String>,
    /// This is the session asking.
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingInvite {
    pub id: String,
    pub access: PairingAccess,
    pub created_at: String,
    pub expires_at: String,
}

/// Devices & access: live sessions (most recently used first) and unused
/// invites (newest first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessList {
    pub sessions: Vec<AccessSession>,
    pub invites: Vec<PendingInvite>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInfo {
    /// The server's version, verbatim; empty when the server does not say.
    pub version: String,
    pub auth_mode: String,
    /// The server speaks pairing v1.
    pub pairing: bool,
}

/// What redeeming an invite yields: everything a client needs to sync, with
/// no password. Connect it with [`SyncSession::connect_hosted`] (it converts
/// into [`HostedCredentials`]).
#[derive(Clone, PartialEq, Eq)]
pub struct PairedCredentials {
    pub server_url: String,
    pub token: String,
    pub user_id: String,
    pub collection_id: String,
    pub vault_key: [u8; 32],
    pub access: PairingAccess,
}

impl std::fmt::Debug for PairedCredentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PairedCredentials")
            .field("server_url", &self.server_url)
            .field("token", &"<redacted>")
            .field("user_id", &self.user_id)
            .field("collection_id", &self.collection_id)
            .field("vault_key", &"<redacted>")
            .field("access", &self.access)
            .finish()
    }
}

impl From<PairedCredentials> for HostedCredentials {
    fn from(paired: PairedCredentials) -> Self {
        Self {
            server_url: paired.server_url,
            token: paired.token,
            user_id: paired.user_id,
            collection_id: paired.collection_id,
            vault_key: paired.vault_key,
            regional_storage: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairingError {
    #[error("not connected to a sync server")]
    NotConnected,
    /// The server does not speak pairing v1: it needs updating.
    #[error("this server needs updating before it can pair agents")]
    ServerTooOld,
    /// Unknown, used, cancelled, or expired — the server answers all alike.
    #[error("that invite is not valid")]
    InviteInvalid,
    /// Not a FUTO Notes invite link. Caught on the device, nothing sent.
    #[error("that is not a FUTO Notes invite link")]
    LinkInvalid,
    /// This session may not do that (an agent, or removing a device).
    #[error("this session can't do that")]
    Forbidden,
    /// The server no longer accepts this session's token.
    #[error("this device's access was removed")]
    AccessRemoved,
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Server(String),
    #[error("{0}")]
    Crypto(String),
}

/// This device as its login sessions name it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DeviceIdentity {
    pub name: Option<String>,
    pub id: Option<String>,
}

static DEVICE_IDENTITY: RwLock<Option<DeviceIdentity>> = RwLock::new(None);

/// Names this device for every later login, process-wide: the server shows
/// `name` in Devices & access and keeps one session per `id`. Empty values
/// are not sent; longer than the server's 100 characters is cut there.
pub fn set_device_identity(name: &str, id: &str) {
    if let Ok(mut current) = DEVICE_IDENTITY.write() {
        *current = DeviceIdentity::new(name, id);
    }
}

impl DeviceIdentity {
    /// Trimmed, empty dropped, cut to the server's limit; `None` when nothing
    /// is left to send.
    fn new(name: &str, id: &str) -> Option<Self> {
        let field = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.chars().take(DEVICE_FIELD_MAX_CHARS).collect())
        };
        let identity = Self {
            name: field(name),
            id: field(id),
        };
        (identity != Self::default()).then_some(identity)
    }
}

pub(crate) fn device_identity() -> Option<DeviceIdentity> {
    DEVICE_IDENTITY
        .read()
        .ok()
        .and_then(|current| current.clone())
}

/// What the server at `server_url` is: its version, login mode, and whether
/// it can pair. Needs no session.
pub async fn server_info(server_url: &str) -> Result<ServerInfo, PairingError> {
    let clients = HttpClients::new().map_err(network)?;
    let http = clients.for_base(server_url).map_err(network)?;
    Ok(info(http.server_document().await.map_err(failure)?))
}

/// Redeems an invite link as a device called `device_name`. The invite is
/// spent whether or not anything after the server's answer succeeds.
pub async fn redeem_invite(
    link: &str,
    device_name: &str,
) -> Result<PairedCredentials, PairingError> {
    let link = parse_invite_link(link).map_err(|_| PairingError::LinkInvalid)?;
    let clients = HttpClients::new().map_err(network)?;
    let http = clients.for_base(&link.base_url).map_err(network)?;
    require_pairing(&http).await?;
    let redeemed = http
        .redeem_invite(&link.token, device_name.trim())
        .await
        .map_err(|error| on_404(error, PairingError::InviteInvalid))?;
    let vault_key = match open_invite_vault_key(&link.secret, &link.token, &redeemed.sealed_key) {
        Ok(key) => key,
        Err(error) => {
            // A session that cannot read a note is no use to anyone; do not
            // leave it on the person's list.
            let _ = http.token(redeemed.token).logout().await;
            return Err(PairingError::Crypto(error.to_string()));
        }
    };
    Ok(PairedCredentials {
        server_url: link.base_url,
        token: redeemed.token,
        user_id: redeemed.user.id,
        collection_id: redeemed.collection_id,
        vault_key,
        access: redeemed.access,
    })
}

impl SyncSession {
    /// Creates a one-time invite for `access` to this session's vault and
    /// returns the link to hand over. Refuses with [`PairingError::ServerTooOld`]
    /// before anything is created when the server cannot pair.
    pub async fn create_invite(&self, access: PairingAccess) -> Result<Invite, PairingError> {
        let (http, base_url, vault_key) = self.pairing_client().await?;
        require_pairing(&http).await?;
        let keys = InviteKeys::generate();
        let sealed = seal_invite_vault_key(&keys.secret, &keys.token, &vault_key)
            .map_err(|error| PairingError::Crypto(error.to_string()))?;
        let created = http
            .create_invite(&keys.token, access, &sealed)
            .await
            .map_err(failure)?;
        Ok(Invite {
            id: created.id,
            link: invite_link(&base_url, &keys.token, &keys.secret),
            access: created.access,
            created_at: created.created_at,
            expires_at: created.expires_at,
        })
    }

    pub async fn invite_status(&self, id: &str) -> Result<InviteStatus, PairingError> {
        let (http, _, _) = self.pairing_client().await?;
        let invite = http
            .invite(id)
            .await
            .map_err(|error| on_404(error, PairingError::InviteInvalid))?;
        status(invite)
    }

    /// Cancels a pending invite. One already used, expired, or cancelled is
    /// left as it is, and that is not an error.
    pub async fn cancel_invite(&self, id: &str) -> Result<(), PairingError> {
        let (http, _, _) = self.pairing_client().await?;
        http.cancel_invite(id)
            .await
            .map_err(|error| on_404(error, PairingError::InviteInvalid))
    }

    pub async fn access_list(&self) -> Result<AccessList, PairingError> {
        let (http, _, _) = self.pairing_client().await?;
        let (sessions, invites) = tokio::join!(http.sessions(), http.pending_invites());
        Ok(AccessList {
            sessions: sessions
                .map_err(failure)?
                .into_iter()
                .map(Into::into)
                .collect(),
            invites: invites
                .map_err(failure)?
                .into_iter()
                .map(|invite| PendingInvite {
                    id: invite.id,
                    access: invite.access,
                    created_at: invite.created_at,
                    expires_at: invite.expires_at,
                })
                .collect(),
        })
    }

    /// Ends an agent's session; its next request is refused. v1 removes
    /// agents only — a password-mode device would silently sign back in — so
    /// a device session is refused here with [`PairingError::Forbidden`]. A
    /// session that is already gone is already removed.
    pub async fn remove_access(&self, session_id: &str) -> Result<(), PairingError> {
        let (http, _, _) = self.pairing_client().await?;
        let sessions = http.sessions().await.map_err(failure)?;
        match sessions.iter().find(|session| session.id == session_id) {
            None => return Ok(()),
            Some(session) if session.kind == SessionKind::Device => {
                return Err(PairingError::Forbidden)
            }
            Some(_) => {}
        }
        match http.delete_session(session_id).await {
            Err(error) if error.is(404) => Ok(()),
            other => other.map_err(failure),
        }
    }

    /// An authorized client for this session's server, its base URL, and the
    /// vault key.
    async fn pairing_client(&self) -> Result<(Http, String, [u8; 32]), PairingError> {
        let state = self.snapshot().await.ok_or(PairingError::NotConnected)?;
        let clients = self.clients().map_err(sync_failure)?;
        let http = connect::client(clients, &state).map_err(sync_failure)?;
        Ok((http, state.base_url, state.vault_key))
    }
}

fn info(document: ServerDocument) -> ServerInfo {
    ServerInfo {
        version: document.version,
        auth_mode: document.auth_mode,
        pairing: document
            .pairing
            .is_some_and(|pairing| pairing.version == PAIRING_VERSION),
    }
}

async fn require_pairing(http: &Http) -> Result<(), PairingError> {
    let document = http.server_document().await.map_err(failure)?;
    if info(document).pairing {
        Ok(())
    } else {
        Err(PairingError::ServerTooOld)
    }
}

fn status(invite: WireInvite) -> Result<InviteStatus, PairingError> {
    Ok(match invite.status.as_str() {
        "pending" => InviteStatus::Pending,
        "used" => InviteStatus::Used {
            session: invite.session.map(Into::into),
        },
        "cancelled" => InviteStatus::Cancelled,
        "expired" => InviteStatus::Expired,
        other => {
            return Err(PairingError::Server(format!(
                "unknown invite status {other:?}"
            )))
        }
    })
}

/// A failed request as the variant a shell acts on.
fn failure(error: HttpError) -> PairingError {
    match error.status {
        None => PairingError::Network(error.message),
        Some(401) => PairingError::AccessRemoved,
        Some(403) => PairingError::Forbidden,
        Some(status) => PairingError::Server(format!("HTTP {status}: {}", error.message)),
    }
}

fn on_404(error: HttpError, gone: PairingError) -> PairingError {
    if error.is(404) {
        gone
    } else {
        failure(error)
    }
}

fn network(error: HttpError) -> PairingError {
    PairingError::Network(error.message)
}

fn sync_failure(error: SyncErrorKind) -> PairingError {
    PairingError::Network(error.message())
}
