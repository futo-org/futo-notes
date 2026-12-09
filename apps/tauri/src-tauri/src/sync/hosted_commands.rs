//! Desktop command surface for hosted sync setup.
//!
//! The engine owns the sequence (`futo_notes_sync::HostedSetup`). These
//! commands hold the one attempt in progress and forward to it, so the
//! frontend's whole job is to open a URL in the system browser and render what
//! comes back — there is no ordering rule on this side to get wrong. The
//! browser's return reaches Rust directly, on a loopback listener
//! (`loopback.rs`), and no command hands the webview a session or storage
//! token (ADR 0014; plan M3).

use std::sync::{Arc, Mutex};

use futo_notes_sync::HostedSetup;
use tauri::{AppHandle, State};

use super::frontend_contract::{
    BillingStatusOutput, EntitlementOutcomeOutput, HostedErrorOutput, PairingCodeOutput,
    PairingOutcomeOutput, RecoveryKeyToSaveOutput, ScannedPairingOutput, SetupStepOutput,
    SignInFlowOutput,
};
use super::password_store::{data_dir, KeyringVaultSecrets};
use crate::application_state::AppState;

/// The hosted setup attempt in progress, if any, plus the scanned pairing code
/// waiting on a confirmation.
///
/// The scan is held **here** rather than handed to the frontend, which is what
/// makes the confirmation sheet a real gate on desktop: the frontend learns the
/// device name and nothing else, so there is no pairing id or public key it
/// could post a vault key to (parent spec user story 16).
#[derive(Default)]
pub(crate) struct HostedSetupState {
    setup: Mutex<Option<Arc<HostedSetup>>>,
    scanned: Mutex<Option<futo_notes_sync::PairingRequest>>,
    /// The sign-in waiting on the browser, if any. At most one: beginning
    /// another closes this one's listener.
    sign_in: Mutex<Option<loopback::LoopbackSignIn>>,
    /// Held across binding a listener, keeping the sign-in in progress and
    /// installing the listener, so two begins (or a begin and a resume) cannot
    /// interleave into a listener waiting on the other one's `state`.
    beginning: tokio::sync::Mutex<()>,
}

impl HostedSetupState {
    fn replace(&self, setup: Arc<HostedSetup>) {
        *self.setup.lock().expect("hosted setup lock") = Some(setup);
    }

    /// Makes `next` the sign-in waiting on the browser, closing whichever
    /// one was. A sign-in whose redirect is already being completed is not cut
    /// off halfway — its code may be spent and its session half kept — so this
    /// waits for it to finish instead.
    async fn replace_sign_in(&self, next: Option<loopback::LoopbackSignIn>) {
        let previous = std::mem::replace(&mut *self.sign_in.lock().expect("sign-in lock"), next);
        if let Some(mut finishing) = previous.and_then(loopback::LoopbackSignIn::stop) {
            let _ = finishing
                .wait_for(|state| *state != loopback::SignInState::Waiting)
                .await;
        }
    }

    /// Whether a sign-in is still waiting on the browser — not one that ended
    /// and is only kept for whoever awaits its outcome.
    fn waiting_sign_in(&self) -> bool {
        self.sign_in
            .lock()
            .expect("sign-in lock")
            .as_ref()
            .is_some_and(|sign_in| *sign_in.subscribe().borrow() == loopback::SignInState::Waiting)
    }

    /// The running attempt. The guard is released before the caller awaits
    /// anything, so a long poll never blocks `cancel_wait`.
    fn current(&self) -> Result<Arc<HostedSetup>, HostedErrorOutput> {
        self.setup
            .lock()
            .expect("hosted setup lock")
            .clone()
            .ok_or(HostedErrorOutput::NotSignedIn)
    }

    /// Holds the scan the confirmation sheet is about. A second scan replaces
    /// the first — what pointing the camera somewhere else means.
    fn hold_scan(&self, request: futo_notes_sync::PairingRequest) {
        *self.scanned.lock().expect("scanned pairing lock") = Some(request);
    }

    /// The scan a confirmation is confirming. Absent means the sheet was never
    /// reached, which is the one thing a confirm must not act on.
    fn held_scan(&self) -> Result<futo_notes_sync::PairingRequest, HostedErrorOutput> {
        self.scanned
            .lock()
            .expect("scanned pairing lock")
            .clone()
            .ok_or(HostedErrorOutput::PairingNotStarted)
    }

    fn forget_scan(&self) {
        *self.scanned.lock().expect("scanned pairing lock") = None;
    }

    /// The running attempt, or a fresh one over this vault's keyring entries.
    ///
    /// A cold start has no attempt and no session in memory, yet must be able
    /// to answer which screen to show — so asking for the step builds the
    /// attempt rather than refusing. The saved session token does the rest.
    fn adopt_or_build(
        &self,
        app: &AppHandle,
        server_url: Option<&str>,
    ) -> Result<Arc<HostedSetup>, HostedErrorOutput> {
        let mut slot = self.setup.lock().expect("hosted setup lock");
        if let Some(setup) = slot.clone() {
            return Ok(setup);
        }
        let setup = Arc::new(build(app, server_url)?);
        *slot = Some(Arc::clone(&setup));
        Ok(setup)
    }
}

/// Which vault this hosted setup is for. Everything the setup keeps is scoped
/// to it, so a failure to resolve it is a failure to reach the secret store —
/// there is nowhere for a key to go, and nothing was kept.
fn vault_root(app: &AppHandle) -> Result<std::path::PathBuf, HostedErrorOutput> {
    crate::vault_location::root(app).map_err(|reason| HostedErrorOutput::SecretStore {
        reason: format!("this vault's location could not be resolved: {reason}"),
    })
}

/// A setup over this vault's keyring entries for its server, so what it keeps
/// survives a restart, stays scoped to one notes root (M3), and is only ever
/// sent back to the server that issued it.
fn build(app: &AppHandle, server_url: Option<&str>) -> Result<HostedSetup, HostedErrorOutput> {
    let root = vault_root(app)?;
    let setup = HostedSetup::at(&chosen_server(
        cfg!(debug_assertions),
        &futo_notes_sync::hosted_server(),
        server_url,
    )?)?;
    let data_dir = data_dir(app).map_err(|reason| HostedErrorOutput::SecretStore { reason })?;
    let secrets = KeyringVaultSecrets::for_vault(root, setup.server_url(), &data_dir)
        .map_err(|reason| HostedErrorOutput::SecretStore { reason })?;
    Ok(setup.with_secrets(Arc::new(secrets)))
}

/// The server a setup is for. The webview may name one in a debug build, which
/// is how the test harness reaches a local stack; a release build syncs with
/// its baked-in address and nothing else, so no script in the webview can
/// point this vault's secrets at another server.
fn chosen_server(
    debug: bool,
    baked: &str,
    asked: Option<&str>,
) -> Result<String, HostedErrorOutput> {
    let normalized = |url: &str| url.trim().trim_end_matches('/').to_owned();
    match asked {
        None => Ok(baked.to_owned()),
        Some(url) if debug || normalized(url) == normalized(baked) => Ok(url.to_owned()),
        Some(_) => Err(HostedErrorOutput::NotHosted {
            reason: format!("this build syncs with {baked} only"),
        }),
    }
}

/// Where hosted sync lives. Compiled in; a debug build can point elsewhere.
#[tauri::command]
pub async fn e2ee_hosted_server_url() -> Result<String, HostedErrorOutput> {
    Ok(futo_notes_sync::hosted_server())
}

/// Which sign-in a server wants — hosted, password, or dev.
#[tauri::command]
pub async fn e2ee_hosted_probe(server_url: String) -> Result<SignInFlowOutput, HostedErrorOutput> {
    futo_notes_sync::probe_sign_in_flow(&server_url)
        .await
        .map(Into::into)
        .map_err(Into::into)
}

/// Stops every wait asked for so far; see `HostedSetup::cancel_wait`.
#[tauri::command]
pub async fn e2ee_hosted_cancel_wait(state: State<'_, AppState>) -> Result<(), HostedErrorOutput> {
    if let Ok(setup) = state.hosted.current() {
        setup.cancel_wait();
    }
    Ok(())
}

#[tauri::command]
pub async fn e2ee_hosted_billing_status(
    state: State<'_, AppState>,
) -> Result<BillingStatusOutput, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup
        .billing_status()
        .await
        .map(Into::into)
        .map_err(Into::into)
}

/// The web checkout URL, to open in the system browser. An account that is
/// already entitled is `alreadySubscribed`.
#[tauri::command]
pub async fn e2ee_hosted_begin_checkout(
    state: State<'_, AppState>,
) -> Result<String, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup.begin_checkout().await.map_err(Into::into)
}

/// A URL for the web payment provider's portal — what "Manage subscription"
/// opens. Minted per press. `managedByStore` means the subscription was
/// bought in an app store and is managed there.
#[tauri::command]
pub async fn e2ee_hosted_billing_portal(
    state: State<'_, AppState>,
) -> Result<String, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup.billing_portal().await.map_err(Into::into)
}

/// Waits for the checkout to make the account entitled.
#[tauri::command]
pub async fn e2ee_hosted_await_entitled(
    state: State<'_, AppState>,
) -> Result<EntitlementOutcomeOutput, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup
        .await_entitled(setup.request_wait())
        .await
        .map(Into::into)
        .map_err(Into::into)
}

/// Which screen the wizard is on. Safe as the very first call on a cold
/// start: it adopts this vault's saved session token rather than needing a
/// sign-in in this process, and nothing about where the person got to last
/// time is read, because nothing is written.
#[tauri::command]
pub async fn e2ee_hosted_current_step(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<SetupStepOutput, HostedErrorOutput> {
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    setup
        .current_step()
        .await
        .map(Into::into)
        .map_err(Into::into)
}

/// Creates the vault. The recovery key it issues is not answered here: the
/// step becomes `saveRecoveryKey` and the save screen reads the key with
/// `e2ee_hosted_recovery_key_to_save`, so a restart before it is confirmed
/// shows the same key again. A second call is refused.
#[tauri::command]
pub async fn e2ee_hosted_create_vault(state: State<'_, AppState>) -> Result<(), HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup.create_vault().await.map_err(Into::into)
}

/// A mistyped character is reported as a typo without anything leaving the
/// device.
#[tauri::command]
pub async fn e2ee_hosted_unlock_with_recovery_key(
    state: State<'_, AppState>,
    typed: String,
) -> Result<(), HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup
        .unlock_with_recovery_key(&typed)
        .await
        .map_err(Into::into)
}

/// Issues a new recovery key, from the account card. **The old key stops
/// working.** Like `e2ee_hosted_create_vault` it answers nothing: the step
/// becomes `saveRecoveryKey`, with `replacesOld` set.
///
/// `vaultKeyChangedElsewhere` means another device re-wrapped in between;
/// nothing was overwritten, and calling this again lands.
#[tauri::command]
pub async fn e2ee_hosted_new_recovery_key(
    state: State<'_, AppState>,
) -> Result<(), HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup.new_recovery_key().await.map_err(Into::into)
}

/// The recovery key this device issued and the person has not yet confirmed
/// saving, for the save screen. Read from the secret store, no request.
/// `null` when there is none.
#[tauri::command]
pub async fn e2ee_hosted_recovery_key_to_save(
    state: State<'_, AppState>,
) -> Result<Option<RecoveryKeyToSaveOutput>, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup
        .recovery_key_to_save()
        .await
        .map(|to_save| to_save.map(Into::into))
        .map_err(Into::into)
}

/// "I saved my recovery key": forgets this device's copy, after which nothing
/// can show the key again. Confirming twice is fine.
#[tauri::command]
pub async fn e2ee_hosted_confirm_recovery_key_saved(
    state: State<'_, AppState>,
) -> Result<(), HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup.confirm_recovery_key_saved().await.map_err(Into::into)
}

/// Whether a recovery key is waiting to be confirmed, read locally with no
/// request, so a cold start can bring the save screen back before anything
/// else.
#[tauri::command]
pub async fn e2ee_hosted_has_unsaved_recovery_key(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<bool, HostedErrorOutput> {
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    setup.has_unsaved_recovery_key().await.map_err(Into::into)
}

/// The name a person gave, or this computer's own.
fn named_or_this_computer(device_name: Option<String>) -> String {
    device_name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(crate::device_identity::computer_name)
}

/// Opens a pairing and returns the code for this device to show as a QR.
/// Called on the **new** device; follow it with `e2ee_hosted_await_pairing`.
///
/// `device_name` is optional because the desktop frontend has no way to know
/// what this computer is called — omitting it means "this computer's own name".
///
/// The one-time keypair's private half never leaves Rust.
#[tauri::command]
pub async fn e2ee_hosted_begin_pairing(
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> Result<PairingCodeOutput, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    let device_name = named_or_this_computer(device_name);
    let code = setup.begin_pairing(&device_name).await?;
    Ok(PairingCodeOutput {
        payload: code.payload,
        expires_at: code.expires_at,
    })
}

/// Reads what a scanner returned, on the **unlocked** device. Parsing only:
/// nothing is sent and no vault key is touched. Rust keeps the scan; the
/// frontend gets the name for the confirmation sheet and calls
/// `e2ee_hosted_confirm_pairing` if the person says yes.
#[tauri::command]
pub async fn e2ee_hosted_complete_pairing(
    state: State<'_, AppState>,
    scanned: String,
) -> Result<ScannedPairingOutput, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    let request = setup.complete_pairing(&scanned)?;
    let shown = ScannedPairingOutput::from(&request);
    state.hosted.hold_scan(request);
    Ok(shown)
}

/// The confirm step: seals this device's vault key to the held scan and posts
/// it to the relay. The only call that sends a vault key anywhere.
#[tauri::command]
pub async fn e2ee_hosted_confirm_pairing(
    state: State<'_, AppState>,
) -> Result<(), HostedErrorOutput> {
    let setup = state.hosted.current()?;
    let request = state.hosted.held_scan()?;
    let sent = setup.confirm_pairing(&request).await;
    // One key per pairing either way: a delivered scan has nothing left to
    // send, and a refused one must not be retried from a stale sheet.
    state.hosted.forget_scan();
    sent.map_err(Into::into)
}

/// Waits on the **new** device for the other one to answer, then keeps the
/// key. `paired` means the vault is unlocked and `e2ee_hosted_current_step`
/// answers `ready`. `e2ee_hosted_cancel_wait` ends it.
#[tauri::command]
pub async fn e2ee_hosted_await_pairing(
    state: State<'_, AppState>,
) -> Result<PairingOutcomeOutput, HostedErrorOutput> {
    let setup = state.hosted.current()?;
    setup
        .await_pairing(setup.request_wait())
        .await
        .map(Into::into)
        .map_err(Into::into)
}

/// Hands this vault's hosted secrets to the sync engine, so a cycle can run.
/// The step after the wizard reaches `ready`, whichever door got it there.
///
/// Like the step and sign out, this builds an attempt when the process has
/// none: the frontend calls it the moment it sees an unlocked vault, which on
/// a restart is before anything else has begun one.
#[tauri::command]
pub async fn e2ee_hosted_connect(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<(), HostedErrorOutput> {
    let root = vault_root(&app)?;
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    setup
        .connect_sync(&state.sync, &root)
        .await
        .map_err(Into::into)
}

/// Whether this vault has hosted secrets to resume, read from the OS secret
/// store with **no request of any kind**.
///
/// What the frontend asks at boot, before it is willing to spend a round trip
/// and while it may have no network at all. `e2ee_hosted_current_step` is not
/// it — that validates the saved token and resolves the collection over the
/// wire, so offline it answers a transport failure rather than "this vault is
/// hosted".
#[tauri::command]
pub async fn e2ee_hosted_has_saved_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<bool, HostedErrorOutput> {
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    setup.has_saved_vault().await.map_err(Into::into)
}

/// One action: revoke the session, forget both secrets, and demote this
/// vault's sync state exactly as `e2ee_disconnect` does. The notes stay.
///
/// Answers with the page that signs the browser out of the FUTO account too,
/// for the frontend to open in the system browser. It carries no
/// `redirect_uri`: the sign-in's loopback listener is one-shot and completes a
/// sign-in, so nothing would be listening, and the page says it is done.
///
/// Like the step, this builds an attempt when the process has none. Sign out
/// is offered from the account card at any time, including as the first thing
/// after a restart, and refusing it there would leave the key and the token on
/// a device whose owner asked for them to be gone.
#[tauri::command]
pub async fn e2ee_hosted_sign_out(
    app: AppHandle,
    state: State<'_, AppState>,
    server_url: Option<String>,
) -> Result<String, HostedErrorOutput> {
    let root = vault_root(&app)?;
    state.hosted.replace_sign_in(None).await;
    let setup = state.hosted.adopt_or_build(&app, server_url.as_deref())?;
    setup.sign_out(&state.sync, &root).await?;
    Ok(setup.signed_out_page(None)?)
}

pub(crate) mod account;
#[cfg(debug_assertions)]
mod debug_sign_in;
pub(crate) mod forget;
mod loopback;
pub(crate) mod sign_in;

#[cfg(test)]
mod tests;
