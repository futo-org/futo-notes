//! The account, its region and its devices, for the account card.

use tauri::{AppHandle, State};

use super::{vault_root, HostedErrorOutput};
use crate::application_state::AppState;
use crate::sync::frontend_contract::{
    AccountOutput, DeviceSessionOutput, RegionOutput, RevokeOutcomeOutput,
};

/// The regions this deployment offers.
#[tauri::command]
pub async fn e2ee_hosted_regions(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<Vec<RegionOutput>, HostedErrorOutput> {
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    Ok(setup.regions().await?.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn e2ee_hosted_account(
    state: State<'_, AppState>,
) -> Result<AccountOutput, HostedErrorOutput> {
    Ok(state.hosted.current()?.account().await?.into())
}

/// The FUTO account's management page for `sub`, to open in the system
/// browser. No `redirect_uri`, as for the sign-out page: its Done button has
/// nowhere on this computer to go.
#[tauri::command]
pub async fn e2ee_hosted_account_page(
    state: State<'_, AppState>,
    sub: String,
) -> Result<String, HostedErrorOutput> {
    Ok(state.hosted.current()?.account_page(&sub, None)?)
}

/// Chooses the region, once. A region already chosen answers with the
/// account as it is.
#[tauri::command]
pub async fn e2ee_hosted_choose_region(
    state: State<'_, AppState>,
    region_id: String,
) -> Result<AccountOutput, HostedErrorOutput> {
    Ok(state
        .hosted
        .current()?
        .choose_region(&region_id)
        .await?
        .into())
}

/// Schedules the account's deletion. `reauthenticationRequired` means: sign
/// in again with `reauthenticate`, then call this again.
#[tauri::command]
pub async fn e2ee_hosted_delete_account(
    state: State<'_, AppState>,
) -> Result<AccountOutput, HostedErrorOutput> {
    Ok(state.hosted.current()?.delete_account().await?.into())
}

#[tauri::command]
pub async fn e2ee_hosted_restore_account(
    state: State<'_, AppState>,
) -> Result<AccountOutput, HostedErrorOutput> {
    Ok(state.hosted.current()?.restore_account().await?.into())
}

/// Every device signed in to this account.
#[tauri::command]
pub async fn e2ee_hosted_sessions(
    state: State<'_, AppState>,
) -> Result<Vec<DeviceSessionOutput>, HostedErrorOutput> {
    Ok(state
        .hosted
        .current()?
        .sessions()
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Signs a device out; this computer's own session signs this computer out.
#[tauri::command]
pub async fn e2ee_hosted_revoke_session(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<RevokeOutcomeOutput, HostedErrorOutput> {
    let root = vault_root(&app)?;
    let setup = state.hosted.current()?;
    Ok(setup
        .revoke_session(&state.sync, &root, &session_id)
        .await?
        .into())
}
