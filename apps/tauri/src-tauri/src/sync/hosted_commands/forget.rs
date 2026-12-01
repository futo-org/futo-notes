//! "Forget this vault", from the sign-in screen: whether there is anything to
//! forget, and the engine's one sequence that forgets it.

use tauri::{AppHandle, State};

use super::{vault_root, HostedErrorOutput};
use crate::application_state::AppState;

/// Whether this vault holds any part of a hosted vault — its key, the account
/// it belongs to, a session or refresh token — read locally. The sign-in
/// screen offers "Forget this vault" only when it does.
#[tauri::command]
pub async fn e2ee_hosted_holds_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<bool, HostedErrorOutput> {
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    setup.holds_vault().await.map_err(Into::into)
}

/// "Forget this vault", from the sign-in screen: the engine's one sequence
/// for a device that may no longer be signed in (a revoked one keeps its key
/// and so refuses any other account). Forgets every hosted secret for this
/// vault and server and demotes its sync state; the notes stay. Any sign-in
/// in progress is dropped first, as sign out does.
#[tauri::command]
pub async fn e2ee_hosted_forget_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<(), HostedErrorOutput> {
    let root = vault_root(&app)?;
    state.hosted.replace_sign_in(None).await;
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    setup
        .forget_vault(&state.sync, &root)
        .await
        .map_err(Into::into)
}
