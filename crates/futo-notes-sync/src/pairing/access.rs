//! The connected device's side: creating and watching invites, and Devices &
//! access, over a self-hosted password session or a hosted one alike.

use futo_notes_core::e2ee::{invite_link, seal_invite_vault_key, InviteKeys};

use super::{
    failure, on_404, require_pairing, sync_failure, AccessList, Invite, InviteStatus,
    PairingAccess, PairingError, PendingInvite, SessionKind,
};
use crate::server::pairing::WireInvite;
use crate::server::{Http, HttpError};
use crate::session::{connect, SyncSession};

impl SyncSession {
    /// Creates a one-time invite for `access` to this session's vault and
    /// returns the link to hand over. Refuses with [`PairingError::ServerTooOld`]
    /// before anything is created when the server cannot pair.
    pub async fn create_invite(&self, access: PairingAccess) -> Result<Invite, PairingError> {
        let client = self.pairing_client().await?;
        require_pairing(&client.http).await?;
        let keys = InviteKeys::generate();
        let sealed = seal_invite_vault_key(&keys.secret, &keys.token, &client.vault_key)
            .map_err(|error| PairingError::Crypto(error.to_string()))?;
        let created = client
            .http
            .create_invite(&keys.token, access, &sealed, &client.collection_id)
            .await
            .map_err(|error| client.failure(error))?;
        Ok(Invite {
            id: created.id,
            link: invite_link(&client.base_url, &keys.token, &keys.secret),
            access: created.access,
            created_at: created.created_at,
            expires_at: created.expires_at,
        })
    }

    pub async fn invite_status(&self, id: &str) -> Result<InviteStatus, PairingError> {
        let client = self.pairing_client().await?;
        let invite = client
            .http
            .invite(id)
            .await
            .map_err(|error| on_404(error, PairingError::InviteInvalid, client.hosted))?;
        status(invite, client.hosted)
    }

    /// Cancels a pending invite, then answers with the invite's status as it
    /// stands after the cancel: `Cancelled`, or `Used` (with its session) when
    /// the agent redeemed it first — the server answers a cancel of a used,
    /// expired, or cancelled invite with success and leaves it as it is. A
    /// shell closes the invite screen only on `Cancelled` (or `Expired`),
    /// shows "Invite used" on `Used`, and keeps the screen on any error.
    pub async fn cancel_invite(&self, id: &str) -> Result<InviteStatus, PairingError> {
        let client = self.pairing_client().await?;
        match client.http.cancel_invite(id).await {
            Err(error) if !error.is(404) => return Err(client.failure(error)),
            // Gone or never there: the status read below says which.
            _ => {}
        }
        let invite = client
            .http
            .invite(id)
            .await
            .map_err(|error| on_404(error, PairingError::InviteInvalid, client.hosted))?;
        status(invite, client.hosted)
    }

    /// Devices & access, on either kind of server: on hosted it replaces the
    /// account's devices list. Each row says whether it is this device
    /// (`current`) and whether it may be removed (`removable`).
    pub async fn access_list(&self) -> Result<AccessList, PairingError> {
        let client = self.pairing_client().await?;
        let (sessions, invites) =
            tokio::join!(client.http.sessions(), client.http.pending_invites());
        let sessions = sessions
            .map_err(|error| client.failure(error))?
            .into_iter()
            .map(|session| session.into_session(client.hosted))
            .collect();
        // A hosted server from before pairing lists sessions but has no
        // invites route: its devices stay listed and removable, with no
        // invites and nothing to pair with.
        let (invites, pairing) = match invites {
            Ok(invites) => (invites, true),
            Err(error) if error.is(404) => (Vec::new(), false),
            Err(error) => return Err(client.failure(error)),
        };
        Ok(AccessList {
            sessions,
            invites: invites
                .into_iter()
                .map(|invite| PendingInvite {
                    id: invite.id,
                    access: invite.access,
                    created_at: invite.created_at,
                    expires_at: invite.expires_at,
                })
                .collect(),
            pairing,
        })
    }

    /// Ends a session; its next request is refused. Only a `removable` row
    /// is removed — anything else is [`PairingError::Forbidden`] — and a
    /// session that is already gone is already removed.
    ///
    /// This device's own hosted session is refused here too: removing it is
    /// a sign-out, which [`crate::HostedSetup::revoke_session`] does whole.
    /// A hosted shell removes every row through that call.
    pub async fn remove_access(&self, session_id: &str) -> Result<(), PairingError> {
        let client = self.pairing_client().await?;
        let sessions = client
            .http
            .sessions()
            .await
            .map_err(|error| client.failure(error))?;
        match sessions
            .into_iter()
            .find(|session| session.id == session_id)
        {
            None => return Ok(()),
            Some(session) => {
                let session = session.into_session(client.hosted);
                if !session.removable || session.current {
                    return Err(PairingError::Forbidden);
                }
            }
        }
        match client.http.delete_session(session_id).await {
            Err(error) if error.is(404) => Ok(()),
            other => other.map_err(|error| client.failure(error)),
        }
    }

    async fn pairing_client(&self) -> Result<PairingClient, PairingError> {
        let state = self.snapshot().await.ok_or(PairingError::NotConnected)?;
        let hosted = self.hosted_login();
        let clients = self.clients().map_err(sync_failure)?;
        let http = connect::client(clients, &state).map_err(sync_failure)?;
        Ok(PairingClient {
            http,
            base_url: state.base_url,
            vault_key: state.vault_key,
            collection_id: state.collection_id,
            hosted,
        })
    }
}

/// An authorized client for a connected session's server, and what a refusal
/// means for that session.
struct PairingClient {
    http: Http,
    base_url: String,
    vault_key: [u8; 32],
    /// The collection `vault_key` belongs to: an invite seals that key, so it
    /// names that collection.
    collection_id: String,
    /// Signed in with hosted credentials: see [`SyncSession::connect_hosted`].
    hosted: bool,
}

impl PairingClient {
    fn failure(&self, error: HttpError) -> PairingError {
        failure(error, self.hosted)
    }
}

/// Whether a session of `kind` may be removed by a device signed in with
/// hosted credentials (`hosted_login`) or a password. One rule for every
/// shell: agents always; devices only on hosted.
pub(crate) fn removable(kind: SessionKind, hosted_login: bool) -> bool {
    kind == SessionKind::Agent || hosted_login
}

fn status(invite: WireInvite, hosted_login: bool) -> Result<InviteStatus, PairingError> {
    Ok(match invite.status.as_str() {
        "pending" => InviteStatus::Pending,
        "used" => InviteStatus::Used {
            session: invite
                .session
                .map(|session| session.into_session(hosted_login)),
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
