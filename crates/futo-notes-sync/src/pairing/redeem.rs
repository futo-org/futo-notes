//! Redeeming an invite: what an agent (the CLI) does with a link.

use std::sync::Arc;

use futo_notes_core::e2ee::{open_invite_vault_key, parse_invite_link};

use super::{network, on_404, require_pairing, PairingAccess, PairingError};
use crate::hosted::VaultSecrets;
use crate::server::HttpClients;
use crate::session::HostedCredentials;

/// What redeeming an invite yields: everything a client needs to sync, with
/// no password. Keep it, then connect it with [`crate::SyncSession::connect_hosted`]
/// through [`PairedCredentials::into_hosted`].
#[derive(Clone, PartialEq, Eq)]
pub struct PairedCredentials {
    pub server_url: String,
    pub token: String,
    pub user_id: String,
    pub collection_id: String,
    pub vault_key: [u8; 32],
    pub access: PairingAccess,
    /// Present exactly when the server keeps blobs in a region (the hosted
    /// service): the rotating token that buys storage access. Keep it in a
    /// [`VaultSecrets`] store (`set_storage_refresh_token`) before the first
    /// sync; the engine rotates it there on every exchange.
    pub storage_refresh_token: Option<String>,
}

impl PairedCredentials {
    /// Whether this server keeps blobs in a region, so connecting needs the
    /// secret store holding [`PairedCredentials::storage_refresh_token`].
    pub fn regional(&self) -> bool {
        self.storage_refresh_token.is_some()
    }

    /// What [`crate::SyncSession::connect_hosted`] takes. `storage` is the secret
    /// store already holding the storage refresh token: required when
    /// [`PairedCredentials::regional`] (without it no blob can move), and
    /// ignored otherwise.
    pub fn into_hosted(self, storage: Option<Arc<dyn VaultSecrets>>) -> HostedCredentials {
        let regional = self.regional();
        HostedCredentials {
            server_url: self.server_url,
            token: self.token,
            user_id: self.user_id,
            collection_id: self.collection_id,
            vault_key: self.vault_key,
            regional_storage: storage.filter(|_| regional),
        }
    }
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
            .field("regional", &self.regional())
            .finish()
    }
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
    let regional = require_pairing(&http).await?.regional_blobs();
    let redeemed = http
        .redeem_invite(&link.token, device_name.trim())
        .await
        .map_err(|error| on_404(error, PairingError::InviteInvalid, false))?;
    let storage_refresh_token = redeemed
        .storage_refresh_token
        .filter(|token| regional && !token.is_empty());
    let vault_key = open_invite_vault_key(&link.secret, &link.token, &redeemed.sealed_key)
        .map_err(|error| PairingError::Crypto(error.to_string()));
    let refusal = match (vault_key, regional && storage_refresh_token.is_none()) {
        (Ok(vault_key), false) => {
            return Ok(PairedCredentials {
                server_url: link.base_url,
                token: redeemed.token,
                user_id: redeemed.user.id,
                collection_id: redeemed.collection_id,
                vault_key,
                access: redeemed.access,
                storage_refresh_token,
            })
        }
        (Err(error), _) => error,
        // A regional server that hands no storage token predates pairing on
        // the hosted service: the agent could never move a note.
        (Ok(_), true) => PairingError::ServerTooOld,
    };
    // A session that cannot read or move a note is no use to anyone; do not
    // leave it on the person's list.
    let _ = http.token(redeemed.token).logout().await;
    Err(refusal)
}
