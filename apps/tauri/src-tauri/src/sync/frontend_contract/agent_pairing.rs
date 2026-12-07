//! Agent pairing wire shapes: server info, invites, Devices & access (on
//! hosted also the account's devices list).
//!
//! Every rule is `futo_notes_sync::pairing`'s; these only carry its answers
//! across IPC. Times are the server's RFC 3339 strings, verbatim.

use serde::{Deserialize, Serialize};

/// Read-only or read/write, for a whole vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) enum InviteAccessOutput {
    Read,
    Write,
}

impl From<futo_notes_sync::PairingAccess> for InviteAccessOutput {
    fn from(access: futo_notes_sync::PairingAccess) -> Self {
        match access {
            futo_notes_sync::PairingAccess::Read => Self::Read,
            futo_notes_sync::PairingAccess::Write => Self::Write,
        }
    }
}

impl From<InviteAccessOutput> for futo_notes_sync::PairingAccess {
    fn from(access: InviteAccessOutput) -> Self {
        match access {
            InviteAccessOutput::Read => Self::Read,
            InviteAccessOutput::Write => Self::Write,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) enum SessionKindOutput {
    Device,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) enum SessionAccessOutput {
    Full,
    Read,
    Write,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct ServerInfoOutput {
    /// Verbatim; empty when the server does not say.
    pub(crate) version: String,
    pub(crate) auth_mode: String,
    pub(crate) pairing: bool,
}

impl From<futo_notes_sync::ServerInfo> for ServerInfoOutput {
    fn from(info: futo_notes_sync::ServerInfo) -> Self {
        Self {
            version: info.version,
            auth_mode: info.auth_mode,
            pairing: info.pairing,
        }
    }
}

/// A fresh invite. `link` holds the secret: it is shown once and never logged.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct InviteOutput {
    pub(crate) id: String,
    pub(crate) link: String,
    pub(crate) access: InviteAccessOutput,
    pub(crate) created_at: String,
    pub(crate) expires_at: String,
}

impl From<futo_notes_sync::Invite> for InviteOutput {
    fn from(invite: futo_notes_sync::Invite) -> Self {
        Self {
            id: invite.id,
            link: invite.link,
            access: invite.access.into(),
            created_at: invite.created_at,
            expires_at: invite.expires_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccessSessionOutput {
    pub(crate) id: String,
    pub(crate) kind: SessionKindOutput,
    pub(crate) access: SessionAccessOutput,
    /// Show it, or `userAgent` when it is null.
    pub(crate) device_name: Option<String>,
    pub(crate) created_at: String,
    pub(crate) last_used_at: String,
    /// Empty when the server does not say.
    pub(crate) expires_at: String,
    /// The address the server saw.
    pub(crate) ip: Option<String>,
    pub(crate) user_agent: String,
    /// This computer's own session.
    pub(crate) current: bool,
    /// Offer Remove only when true: agents always, devices only on hosted
    /// (where removing `current` signs this computer out).
    pub(crate) removable: bool,
}

impl From<futo_notes_sync::AccessSession> for AccessSessionOutput {
    fn from(session: futo_notes_sync::AccessSession) -> Self {
        use futo_notes_sync::{SessionAccess, SessionKind};
        Self {
            id: session.id,
            kind: match session.kind {
                SessionKind::Device => SessionKindOutput::Device,
                SessionKind::Agent => SessionKindOutput::Agent,
            },
            access: match session.access {
                SessionAccess::Full => SessionAccessOutput::Full,
                SessionAccess::Read => SessionAccessOutput::Read,
                SessionAccess::Write => SessionAccessOutput::Write,
            },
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum InviteStatusOutput {
    Pending,
    /// `session` is the one it created, while that still exists.
    Used {
        session: Option<AccessSessionOutput>,
    },
    Cancelled,
    Expired,
}

impl From<futo_notes_sync::InviteStatus> for InviteStatusOutput {
    fn from(status: futo_notes_sync::InviteStatus) -> Self {
        use futo_notes_sync::InviteStatus;
        match status {
            InviteStatus::Pending => Self::Pending,
            InviteStatus::Used { session } => Self::Used {
                session: session.map(Into::into),
            },
            InviteStatus::Cancelled => Self::Cancelled,
            InviteStatus::Expired => Self::Expired,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingInviteOutput {
    pub(crate) id: String,
    pub(crate) access: InviteAccessOutput,
    pub(crate) created_at: String,
    pub(crate) expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccessListOutput {
    /// Most recently used first.
    pub(crate) sessions: Vec<AccessSessionOutput>,
    /// Newest first.
    pub(crate) invites: Vec<PendingInviteOutput>,
    /// The server can pair. False on a hosted server from before pairing:
    /// still show the sessions (and Remove), but no invites and no pair row.
    pub(crate) pairing: bool,
}

impl From<futo_notes_sync::AccessList> for AccessListOutput {
    fn from(list: futo_notes_sync::AccessList) -> Self {
        Self {
            sessions: list.sessions.into_iter().map(Into::into).collect(),
            invites: list
                .invites
                .into_iter()
                .map(|invite| PendingInviteOutput {
                    id: invite.id,
                    access: invite.access.into(),
                    created_at: invite.created_at,
                    expires_at: invite.expires_at,
                })
                .collect(),
            pairing: list.pairing,
        }
    }
}

/// The fixed values the screens print: where the CLI and the server update
/// instructions live, and how long an invite lasts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairingLinksOutput {
    pub(crate) cli_info_url: String,
    pub(crate) server_update_url: String,
    pub(crate) invite_minutes: u32,
}

impl PairingLinksOutput {
    pub(crate) fn current() -> Self {
        Self {
            cli_info_url: futo_notes_sync::CLI_INFO_URL.to_owned(),
            server_update_url: futo_notes_sync::SERVER_UPDATE_URL.to_owned(),
            invite_minutes: futo_notes_sync::INVITE_MINUTES,
        }
    }
}

/// `futo_notes_sync::PairingError` as a variant per thing a person does about
/// it; `reason` carries the sentence where there is one, as in the hosted
/// contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum PairingErrorOutput {
    NotConnected,
    ServerTooOld,
    InviteInvalid,
    LinkInvalid,
    Forbidden,
    /// A self-hosted password session expired: sign in again with the stored
    /// password and try once more.
    AccessRemoved,
    /// A hosted session was refused: show the hosted "sign in again" state.
    /// Never a password retry.
    SignInAgain,
    Network {
        reason: String,
    },
    Server {
        reason: String,
    },
    Crypto {
        reason: String,
    },
}

impl From<futo_notes_sync::PairingError> for PairingErrorOutput {
    fn from(error: futo_notes_sync::PairingError) -> Self {
        use futo_notes_sync::PairingError;
        match error {
            PairingError::NotConnected => Self::NotConnected,
            PairingError::ServerTooOld => Self::ServerTooOld,
            PairingError::InviteInvalid => Self::InviteInvalid,
            PairingError::LinkInvalid => Self::LinkInvalid,
            PairingError::Forbidden => Self::Forbidden,
            PairingError::AccessRemoved => Self::AccessRemoved,
            PairingError::SignInAgain => Self::SignInAgain,
            PairingError::Network(reason) => Self::Network { reason },
            PairingError::Server(reason) => Self::Server { reason },
            PairingError::Crypto(reason) => Self::Crypto { reason },
        }
    }
}
