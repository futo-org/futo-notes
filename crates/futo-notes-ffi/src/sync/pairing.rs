//! Agent pairing, on a self-hosted server and on the hosted service,
//! projected to Swift and Kotlin.
//!
//! Every rule is `futo_notes_sync::pairing`'s; this only converts types. The
//! connected `SyncClient` creates and watches invites and lists and removes
//! access, whichever way it signed in. On hosted, Devices & access is the
//! account's devices list, and a row is removed with
//! `HostedSetupClient.revoke_session`. Redeeming an invite is the CLI's job and is not exported: no shell
//! should ever hold a vault key that arrived as bytes.

use std::sync::Arc;

use futo_notes_sync as sync;

use super::{off_caller, SyncClient};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PairingAccess {
    Read,
    Write,
}

impl From<sync::PairingAccess> for PairingAccess {
    fn from(access: sync::PairingAccess) -> Self {
        match access {
            sync::PairingAccess::Read => Self::Read,
            sync::PairingAccess::Write => Self::Write,
        }
    }
}

impl From<PairingAccess> for sync::PairingAccess {
    fn from(access: PairingAccess) -> Self {
        match access {
            PairingAccess::Read => Self::Read,
            PairingAccess::Write => Self::Write,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionKind {
    Device,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionAccess {
    Full,
    Read,
    Write,
}

/// A freshly created invite. `link` carries the secret: show it once, never
/// log it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Invite {
    pub id: String,
    pub link: String,
    pub access: PairingAccess,
    pub created_at: String,
    pub expires_at: String,
}

/// One live session: a device that signed in, or an agent that redeemed an
/// invite. Times are RFC 3339 UTC; `ip` is what the server saw. Show
/// `device_name`, or `user_agent` when it is absent.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AccessSession {
    pub id: String,
    pub kind: SessionKind,
    pub access: SessionAccess,
    pub device_name: Option<String>,
    pub created_at: String,
    pub last_used_at: String,
    /// Empty when the server does not say.
    pub expires_at: String,
    pub ip: Option<String>,
    pub user_agent: String,
    /// This device's own session.
    pub current: bool,
    /// Offer Remove only when true: agents always, devices only on hosted
    /// (where removing `current` signs this device out).
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum InviteStatus {
    Pending,
    /// `session` is the session the invite created, while it still exists.
    Used {
        session: Option<AccessSession>,
    },
    Cancelled,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PendingInvite {
    pub id: String,
    pub access: PairingAccess,
    pub created_at: String,
    pub expires_at: String,
}

/// Devices & access: sessions most recently used first, unused invites
/// newest first.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AccessList {
    pub sessions: Vec<AccessSession>,
    pub invites: Vec<PendingInvite>,
    /// The server can pair. False on a hosted server from before pairing:
    /// still show the sessions (and Remove), but no invites and no pair row.
    pub pairing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerInfo {
    /// Verbatim; empty when the server does not say.
    pub version: String,
    pub auth_mode: String,
    /// The server speaks pairing v1. When false, the pair row is disabled.
    pub pairing: bool,
}

/// What a pairing call can fail with. The sentence field is `reason`, never
/// `message` (a Kotlin `Exception` overload clash; see `HostedError`).
#[derive(Debug, PartialEq, Eq, uniffi::Error, thiserror::Error)]
pub enum PairingError {
    #[error("not connected to a sync server")]
    NotConnected,
    #[error("this server needs updating before it can pair agents")]
    ServerTooOld,
    #[error("that invite is not valid")]
    InviteInvalid,
    #[error("that is not a FUTO Notes invite link")]
    LinkInvalid,
    #[error("this session can't do that")]
    Forbidden,
    /// A self-hosted password session's token was refused (it expires after
    /// 7 days): sign in again with the stored password, try once more.
    #[error("this device's access was removed")]
    AccessRemoved,
    /// A hosted session's token was refused: show the hosted "sign in again"
    /// state (a hosted reconnect lands there). Never a password retry.
    #[error("signed out of FUTO; sign in again")]
    SignInAgain,
    #[error("{reason}")]
    Network { reason: String },
    #[error("{reason}")]
    Server { reason: String },
    #[error("{reason}")]
    Crypto { reason: String },
}

impl From<sync::PairingError> for PairingError {
    fn from(error: sync::PairingError) -> Self {
        match error {
            sync::PairingError::NotConnected => Self::NotConnected,
            sync::PairingError::ServerTooOld => Self::ServerTooOld,
            sync::PairingError::InviteInvalid => Self::InviteInvalid,
            sync::PairingError::LinkInvalid => Self::LinkInvalid,
            sync::PairingError::Forbidden => Self::Forbidden,
            sync::PairingError::AccessRemoved => Self::AccessRemoved,
            sync::PairingError::SignInAgain => Self::SignInAgain,
            sync::PairingError::Network(reason) => Self::Network { reason },
            sync::PairingError::Server(reason) => Self::Server { reason },
            sync::PairingError::Crypto(reason) => Self::Crypto { reason },
        }
    }
}

impl From<sync::SessionKind> for SessionKind {
    fn from(kind: sync::SessionKind) -> Self {
        match kind {
            sync::SessionKind::Device => Self::Device,
            sync::SessionKind::Agent => Self::Agent,
        }
    }
}

impl From<sync::SessionAccess> for SessionAccess {
    fn from(access: sync::SessionAccess) -> Self {
        match access {
            sync::SessionAccess::Full => Self::Full,
            sync::SessionAccess::Read => Self::Read,
            sync::SessionAccess::Write => Self::Write,
        }
    }
}

impl From<sync::Invite> for Invite {
    fn from(invite: sync::Invite) -> Self {
        Self {
            id: invite.id,
            link: invite.link,
            access: invite.access.into(),
            created_at: invite.created_at,
            expires_at: invite.expires_at,
        }
    }
}

impl From<sync::AccessSession> for AccessSession {
    fn from(session: sync::AccessSession) -> Self {
        Self {
            id: session.id,
            kind: session.kind.into(),
            access: session.access.into(),
            device_name: session.device_name,
            created_at: session.created_at,
            last_used_at: session.last_used_at,
            expires_at: session.expires_at,
            ip: session.ip,
            user_agent: session.user_agent,
            current: session.current,
            removable: session.removable,
        }
    }
}

impl From<sync::InviteStatus> for InviteStatus {
    fn from(status: sync::InviteStatus) -> Self {
        match status {
            sync::InviteStatus::Pending => Self::Pending,
            sync::InviteStatus::Used { session } => Self::Used {
                session: session.map(Into::into),
            },
            sync::InviteStatus::Cancelled => Self::Cancelled,
            sync::InviteStatus::Expired => Self::Expired,
        }
    }
}

impl From<sync::PendingInvite> for PendingInvite {
    fn from(invite: sync::PendingInvite) -> Self {
        Self {
            id: invite.id,
            access: invite.access.into(),
            created_at: invite.created_at,
            expires_at: invite.expires_at,
        }
    }
}

impl From<sync::AccessList> for AccessList {
    fn from(list: sync::AccessList) -> Self {
        Self {
            sessions: list.sessions.into_iter().map(Into::into).collect(),
            invites: list.invites.into_iter().map(Into::into).collect(),
            pairing: list.pairing,
        }
    }
}

impl From<sync::ServerInfo> for ServerInfo {
    fn from(info: sync::ServerInfo) -> Self {
        Self {
            version: info.version,
            auth_mode: info.auth_mode,
            pairing: info.pairing,
        }
    }
}

/// The server's version, login mode, and whether it can pair. Needs no
/// session.
#[uniffi::export(async_runtime = "tokio")]
pub async fn server_info(server_url: String) -> Result<ServerInfo, PairingError> {
    off_caller(async move { Ok(sync::server_info(&server_url).await?.into()) }).await
}

/// Names this device for every later login (process-wide). Call once at
/// startup: iOS `UIDevice.current.name` + `identifierForVendor`, Android the
/// QR-pairing device name + `Settings.Secure.ANDROID_ID`.
#[uniffi::export]
pub fn set_device_identity(name: String, id: String) {
    sync::set_device_identity(&name, &id);
}

/// Where the invite prompt sends an agent to install the CLI.
#[uniffi::export]
pub fn pairing_cli_info_url() -> String {
    sync::CLI_INFO_URL.to_owned()
}

/// The "How to update your server" link.
#[uniffi::export]
pub fn pairing_server_update_url() -> String {
    sync::SERVER_UPDATE_URL.to_owned()
}

/// How long an unused invite lives, for the fine print and the prompt.
#[uniffi::export]
pub fn pairing_invite_minutes() -> u32 {
    sync::INVITE_MINUTES
}

#[uniffi::export(async_runtime = "tokio")]
impl SyncClient {
    /// A one-time invite for `access` to this client's vault.
    pub async fn create_invite(
        self: Arc<Self>,
        access: PairingAccess,
    ) -> Result<Invite, PairingError> {
        off_caller(async move {
            let (session, _) = self.parts();
            Ok(session.create_invite(access.into()).await?.into())
        })
        .await
    }

    /// Poll every 2 s while the invite screen is visible.
    pub async fn invite_status(self: Arc<Self>, id: String) -> Result<InviteStatus, PairingError> {
        off_caller(async move {
            let (session, _) = self.parts();
            Ok(session.invite_status(&id).await?.into())
        })
        .await
    }

    /// Cancels, then answers the invite's status after the cancel:
    /// `Cancelled`, or `Used` when the agent redeemed it first. Close the
    /// invite screen only on `Cancelled`/`Expired`; show "Invite used" on
    /// `Used`; keep the screen on an error.
    pub async fn cancel_invite(self: Arc<Self>, id: String) -> Result<InviteStatus, PairingError> {
        off_caller(async move {
            let (session, _) = self.parts();
            Ok(session.cancel_invite(&id).await?.into())
        })
        .await
    }

    pub async fn access_list(self: Arc<Self>) -> Result<AccessList, PairingError> {
        off_caller(async move {
            let (session, _) = self.parts();
            Ok(session.access_list().await?.into())
        })
        .await
    }

    /// Removes a `removable` row other than this device's own; anything else
    /// is `Forbidden`. On hosted use `HostedSetupClient.revoke_session`,
    /// which also removes this device (by signing it out).
    pub async fn remove_access(self: Arc<Self>, session_id: String) -> Result<(), PairingError> {
        off_caller(async move {
            let (session, _) = self.parts();
            Ok(session.remove_access(&session_id).await?)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constants_cross_unchanged() {
        assert_eq!(pairing_cli_info_url(), sync::CLI_INFO_URL);
        assert_eq!(pairing_server_update_url(), sync::SERVER_UPDATE_URL);
        assert_eq!(pairing_invite_minutes(), 30);
    }

    #[test]
    fn every_engine_error_crosses_as_its_own_variant() {
        let cases = [
            (sync::PairingError::NotConnected, PairingError::NotConnected),
            (sync::PairingError::ServerTooOld, PairingError::ServerTooOld),
            (
                sync::PairingError::InviteInvalid,
                PairingError::InviteInvalid,
            ),
            (sync::PairingError::LinkInvalid, PairingError::LinkInvalid),
            (sync::PairingError::Forbidden, PairingError::Forbidden),
            (
                sync::PairingError::AccessRemoved,
                PairingError::AccessRemoved,
            ),
            (sync::PairingError::SignInAgain, PairingError::SignInAgain),
            (
                sync::PairingError::Network("n".into()),
                PairingError::Network { reason: "n".into() },
            ),
            (
                sync::PairingError::Server("s".into()),
                PairingError::Server { reason: "s".into() },
            ),
            (
                sync::PairingError::Crypto("c".into()),
                PairingError::Crypto { reason: "c".into() },
            ),
        ];
        for (engine, projected) in cases {
            assert_eq!(PairingError::from(engine), projected);
        }
    }

    #[test]
    fn a_used_invite_carries_its_session_across() {
        let engine = sync::InviteStatus::Used {
            session: Some(sync::AccessSession {
                id: "s".into(),
                kind: sync::SessionKind::Agent,
                access: sync::SessionAccess::Read,
                device_name: Some("agent".into()),
                created_at: "c".into(),
                last_used_at: "l".into(),
                expires_at: "e".into(),
                ip: Some("203.0.113.9".into()),
                user_agent: "ua".into(),
                current: false,
                removable: true,
            }),
        };
        assert_eq!(
            InviteStatus::from(engine),
            InviteStatus::Used {
                session: Some(AccessSession {
                    id: "s".into(),
                    kind: SessionKind::Agent,
                    access: SessionAccess::Read,
                    device_name: Some("agent".into()),
                    created_at: "c".into(),
                    last_used_at: "l".into(),
                    expires_at: "e".into(),
                    ip: Some("203.0.113.9".into()),
                    user_agent: "ua".into(),
                    current: false,
                    removable: true,
                }),
            }
        );
    }

    /// A disconnected client says so instead of reaching for a server.
    #[tokio::test]
    async fn a_disconnected_client_is_not_connected() {
        let client = SyncClient::new("/nonexistent".into(), "http://127.0.0.1:1".into());
        assert_eq!(
            client.clone().access_list().await.unwrap_err(),
            PairingError::NotConnected
        );
        assert_eq!(
            client
                .create_invite(PairingAccess::Write)
                .await
                .unwrap_err(),
            PairingError::NotConnected
        );
    }
}
