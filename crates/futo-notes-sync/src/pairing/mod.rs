//! Agent pairing v1, on a self-hosted server and on the hosted service alike.
//!
//! A connected device creates an invite: a one-time link whose fragment holds
//! the secret that unwraps the vault key it uploads with the invite. Creating
//! it is the approval. Whoever redeems the link (an agent running the CLI)
//! gets its own session, read-only or read/write, and the vault key — never
//! the password. The person sees and removes agents in Devices & access,
//! which on the hosted service is also the account's devices list.
//!
//! Every rule lives here; shells only render. The crypto is
//! `futo_notes_core::e2ee::invite`.

use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::server::pairing::ServerDocument;
use crate::server::{Http, HttpClients, HttpError};
use crate::sync::SyncErrorKind;

mod access;
mod redeem;
#[cfg(test)]
mod tests;

pub(crate) use access::removable;
pub use redeem::{redeem_invite, PairedCredentials};

/// Where an agent (or a person) learns to install the CLI; the invite prompt
/// links it. The raw file, not GitLab's rendered page, so an agent fetching it
/// gets the plain steps without a JavaScript-rendered page around them.
pub const CLI_INFO_URL: &str =
    "https://gitlab.futo.org/futo-notes/futo-notes/-/raw/main/apps/cli/README.md";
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

/// One live session on the account: a device that signed in, or an agent
/// that redeemed an invite. Times are RFC 3339 UTC, verbatim from the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessSession {
    pub id: String,
    pub kind: SessionKind,
    pub access: SessionAccess,
    /// The name the device or agent gave; `None` when it gave none, in which
    /// case show `user_agent`.
    pub device_name: Option<String>,
    pub created_at: String,
    pub last_used_at: String,
    /// When the session lapses unless used; sessions slide with use. Empty
    /// when the server does not say.
    pub expires_at: String,
    /// The address the server saw, not something the client claimed.
    pub ip: Option<String>,
    /// The User-Agent that signed in; may be empty.
    pub user_agent: String,
    /// This is the session asking.
    pub current: bool,
    /// Whether the person may remove it from this device: always for an
    /// agent; for a device only on the hosted service, where a removed
    /// device has to sign in again in a browser. A self-hosted password
    /// device would silently sign back in, so it is not offered there.
    /// Removing the `current` row on hosted signs this device out.
    pub removable: bool,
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
    /// The server has the invite routes (pairing v1). `false` is a hosted
    /// server from before pairing: the sessions are still there to show and
    /// remove, but there is nothing to pair with.
    pub pairing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInfo {
    /// The server's version, verbatim; empty when the server does not say.
    pub version: String,
    pub auth_mode: String,
    /// The server speaks pairing v1.
    pub pairing: bool,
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
    /// The server no longer accepts this password session's token. It
    /// expires after a fixed time, so a shell signs in again with the stored
    /// password and tries the call once more.
    #[error("this device's access was removed")]
    AccessRemoved,
    /// The server no longer accepts this hosted session's token. There is no
    /// password to retry with: show the hosted "sign in again" state (a
    /// hosted reconnect drops the dead token and lands there). Never retried.
    #[error("signed out of FUTO; sign in again")]
    SignInAgain,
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
    Ok(info(
        http.server_document()
            .await
            .map_err(|error| failure(error, false))?,
    ))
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

/// The server's document, once it is known to speak pairing v1.
async fn require_pairing(http: &Http) -> Result<ServerDocument, PairingError> {
    let document = http
        .server_document()
        .await
        .map_err(|error| failure(error, false))?;
    if document
        .pairing
        .as_ref()
        .is_some_and(|pairing| pairing.version == PAIRING_VERSION)
    {
        Ok(document)
    } else {
        Err(PairingError::ServerTooOld)
    }
}

/// A failed request as the variant a shell acts on. A refused token means
/// something different for a hosted session (`hosted_login`) than for a
/// password one; see [`PairingError::SignInAgain`].
fn failure(error: HttpError, hosted_login: bool) -> PairingError {
    match error.status {
        None => PairingError::Network(error.message),
        Some(401) if hosted_login => PairingError::SignInAgain,
        Some(401) => PairingError::AccessRemoved,
        Some(403) => PairingError::Forbidden,
        Some(status) => PairingError::Server(format!("HTTP {status}: {}", error.message)),
    }
}

fn on_404(error: HttpError, gone: PairingError, hosted_login: bool) -> PairingError {
    if error.is(404) {
        gone
    } else {
        failure(error, hosted_login)
    }
}

fn network(error: HttpError) -> PairingError {
    PairingError::Network(error.message)
}

fn sync_failure(error: SyncErrorKind) -> PairingError {
    PairingError::Network(error.message())
}
