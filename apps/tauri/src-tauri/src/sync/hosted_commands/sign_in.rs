//! Signing in: the browser, the loopback listener it comes back to, and the
//! wait for it (`loopback.rs` owns the listener itself).

use std::sync::Arc;

use tauri::{AppHandle, State};

#[cfg(debug_assertions)]
use super::debug_sign_in;
use super::{build, loopback, HostedErrorOutput};
use crate::application_state::AppState;
use crate::sync::frontend_contract::{ReturnPageInput, SignInOutcomeOutput};

/// Starts an attempt and a sign-in, and answers with the URL to open in the
/// system browser. The browser comes back to a loopback listener on a port the
/// OS picks, which completes the sign-in in Rust; `e2ee_hosted_await_sign_in`
/// says how it ended. `reauthenticate` makes the provider ask for credentials
/// again, which deleting the account needs. `return_page` is what the browser
/// shows when it comes back.
///
/// Calling this again abandons the previous attempt and closes its listener,
/// which is what a person pressing the button a second time means.
#[tauri::command]
pub async fn e2ee_hosted_begin_sign_in(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
    reauthenticate: bool,
    return_page: ReturnPageInput,
) -> Result<String, HostedErrorOutput> {
    let _beginning = state.hosted.beginning.lock().await;
    let setup = Arc::new(build(&app, server_url.as_deref())?);
    state.hosted.replace_sign_in(None).await;
    state.hosted.replace(Arc::clone(&setup));
    let (listener, port) = loopback::bind(0)
        .await
        .map_err(|error| HostedErrorOutput::Network {
            reason: format!("cannot listen for the browser's return: {error}"),
        })?;
    let url = setup
        .begin_sign_in(
            &futo_notes_sync::loopback_redirect_uri(port),
            reauthenticate,
        )
        .await?;
    state
        .hosted
        .replace_sign_in(Some(loopback::listen(
            listener,
            setup,
            crate::device_identity::computer_name(),
            return_page,
            Some(url.clone()),
        )))
        .await;
    Ok(url)
}

/// Listens again for a sign-in this vault began before the app last quit,
/// while the browser can still finish it: on the port that sign-in asked the
/// browser to come back to, since that is the only address its redirect
/// carries. `false` when there is none, or when that port is taken now — the
/// sign-in in progress is then forgotten, and the person signs in again.
#[tauri::command]
pub async fn e2ee_hosted_resume_sign_in(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
    return_page: ReturnPageInput,
) -> Result<bool, HostedErrorOutput> {
    let _beginning = state.hosted.beginning.lock().await;
    if state.hosted.waiting_sign_in() {
        return Ok(true);
    }
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    let Some(redirect) = setup.pending_sign_in_redirect().await? else {
        return Ok(false);
    };
    let port = url::Url::parse(&redirect)
        .ok()
        .filter(|url| url.scheme() == "http")
        .and_then(|url| url.port());
    let bound = match port {
        Some(port) => loopback::bind(port).await.ok(),
        None => None,
    };
    let Some((listener, _)) = bound else {
        setup.cancel_sign_in().await?;
        return Ok(false);
    };
    state
        .hosted
        .replace_sign_in(Some(loopback::listen(
            listener,
            setup,
            crate::device_identity::computer_name(),
            return_page,
            None,
        )))
        .await;
    Ok(true)
}

/// Waits for the sign-in the browser was sent to. A failure the person can act
/// on (a refused or expired sign-in, another account than this vault's) is the
/// error; `cancelled` covers there being nothing to wait for.
#[tauri::command]
pub async fn e2ee_hosted_await_sign_in(
    state: State<'_, AppState>,
) -> Result<SignInOutcomeOutput, HostedErrorOutput> {
    let receiver = state
        .hosted
        .sign_in
        .lock()
        .expect("sign-in lock")
        .as_ref()
        .map(loopback::LoopbackSignIn::subscribe);
    let Some(mut receiver) = receiver else {
        return Ok(SignInOutcomeOutput::Cancelled);
    };
    let ended = receiver
        .wait_for(|state| *state != loopback::SignInState::Waiting)
        .await
        .map(|state| state.clone())
        .unwrap_or(loopback::SignInState::Cancelled);
    match ended {
        loopback::SignInState::SignedIn(session) => Ok(SignInOutcomeOutput::SignedIn { session }),
        loopback::SignInState::Failed(error) => Err(error),
        loopback::SignInState::TimedOut => Ok(SignInOutcomeOutput::TimedOut),
        loopback::SignInState::Waiting | loopback::SignInState::Cancelled => {
            Ok(SignInOutcomeOutput::Cancelled)
        }
    }
}

/// Forgets the sign-in in progress and stops listening: the browser was
/// abandoned. A redirect that arrives afterwards finds nothing listening.
#[tauri::command]
pub async fn e2ee_hosted_cancel_sign_in(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<(), HostedErrorOutput> {
    state.hosted.replace_sign_in(None).await;
    state
        .hosted
        .adopt_or_build(&app, server_url.as_deref())?
        .cancel_sign_in()
        .await
        .map_err(Into::into)
}

/// Debug builds only — a release build compiles no such command: finishes the
/// sign-in waiting on the browser as the test user `sub`, through the hosted
/// test stack's mock identity provider, by delivering the redirect to this
/// app's own listener. What Puppet uses in place of a browser; refuses
/// anything but a local test stack.
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn e2ee_hosted_debug_finish_sign_in(
    state: State<'_, AppState>,
    sub: String,
    email: Option<String>,
) -> Result<(), HostedErrorOutput> {
    let start_url = state
        .hosted
        .sign_in
        .lock()
        .expect("sign-in lock")
        .as_ref()
        .and_then(|sign_in| sign_in.start_url.clone())
        .ok_or_else(|| HostedErrorOutput::Server {
            reason: "no sign-in this process began is waiting for the browser".into(),
        })?;
    crate::background_tasks::blocking(move || {
        debug_sign_in::finish(&start_url, &sub, email.as_deref())
    })
    .await
    .map_err(|reason| HostedErrorOutput::Server { reason })
}
