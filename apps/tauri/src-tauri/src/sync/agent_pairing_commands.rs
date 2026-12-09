//! Desktop command surface for agent pairing, on a self-hosted server and on
//! the hosted service.
//!
//! Each command forwards one `futo_notes_sync::pairing` call over the
//! connected session on `AppState`, whichever way it signed in; the frontend
//! only renders the answers. On hosted, a row is removed with
//! `e2ee_hosted_revoke_session` instead of `e2ee_access_remove`.

use tauri::State;

use super::frontend_contract::{
    AccessListOutput, InviteAccessOutput, InviteOutput, InviteStatusOutput, PairingErrorOutput,
    PairingLinksOutput, ServerInfoOutput,
};
use crate::application_state::AppState;

/// What the server at `server_url` is: its version and whether it can pair.
#[tauri::command]
pub async fn e2ee_server_info(server_url: String) -> Result<ServerInfoOutput, PairingErrorOutput> {
    Ok(futo_notes_sync::server_info(&server_url).await?.into())
}

#[tauri::command]
pub fn e2ee_pairing_links() -> PairingLinksOutput {
    PairingLinksOutput::current()
}

/// Creates a one-time invite to this vault. Creating it is the approval.
#[tauri::command]
pub async fn e2ee_invite_create(
    state: State<'_, AppState>,
    access: InviteAccessOutput,
) -> Result<InviteOutput, PairingErrorOutput> {
    Ok(state.sync.create_invite(access.into()).await?.into())
}

#[tauri::command]
pub async fn e2ee_invite_status(
    state: State<'_, AppState>,
    id: String,
) -> Result<InviteStatusOutput, PairingErrorOutput> {
    Ok(state.sync.invite_status(&id).await?.into())
}

/// Cancels, then answers the invite's status after the cancel: `cancelled`,
/// or `used` when the agent redeemed it first.
#[tauri::command]
pub async fn e2ee_invite_cancel(
    state: State<'_, AppState>,
    id: String,
) -> Result<InviteStatusOutput, PairingErrorOutput> {
    Ok(state.sync.cancel_invite(&id).await?.into())
}

#[tauri::command]
pub async fn e2ee_access_list(
    state: State<'_, AppState>,
) -> Result<AccessListOutput, PairingErrorOutput> {
    Ok(state.sync.access_list().await?.into())
}

/// Ends a `removable` session other than this computer's own; anything else
/// is refused by the engine (`forbidden`).
#[tauri::command]
pub async fn e2ee_access_remove(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), PairingErrorOutput> {
    Ok(state.sync.remove_access(&session_id).await?)
}
