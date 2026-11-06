//! Desktop self-update: the capability policy and the one check → download →
//! install → restart workflow. Every exit saves the open note first:
//! `RunEvent::Exit` (`EditorHostState::close_all`) after a restart, and the
//! Windows installer's before-exit hook (`EditorHostState::save_attached`).

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::application_state::AppState;

pub(crate) fn self_update_supported(os: &str, appimage_present: bool) -> bool {
    match os {
        "linux" => appimage_present,
        "macos" | "windows" => true,
        _ => false,
    }
}

#[tauri::command]
pub async fn app_self_update_supported() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    self_update_supported(std::env::consts::OS, std::env::var("APPIMAGE").is_ok())
}

/// The update the last check found; the install applies this one.
#[derive(Default)]
pub(crate) struct CheckedUpdate {
    update: Mutex<Option<Update>>,
    /// Set from the install's start until the app exits, or until it fails.
    installing: AtomicBool,
}

impl CheckedUpdate {
    /// Runs `install` unless one already runs. A failed install frees the slot,
    /// so Retry works; a successful one holds it until the app exits.
    async fn install_once(
        &self,
        install: impl Future<Output = Result<(), String>>,
    ) -> Result<(), String> {
        if self.installing.swap(true, Ordering::SeqCst) {
            return Err("an update is already installing".to_owned());
        }
        let installed = install.await;
        if installed.is_err() {
            self.installing.store(false, Ordering::SeqCst);
        }
        installed
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateSummary {
    version: String,
    current_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
}

/// How long a check may take. The download has no limit: the plugin builds the
/// `Update` without one.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// What the page renders while an install runs.
#[derive(Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub(crate) enum InstallProgress {
    Downloading { received: u64, total: Option<u64> },
    Downloaded,
}

#[tauri::command]
pub(crate) async fn app_update_check(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<UpdateSummary>, String> {
    let exiting = app.clone();
    let update = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        // Replaces the plugin's hook. The Windows installer ends the process with
        // `std::process::exit`, so `RunEvent::Exit` never runs: save here, then do
        // what the plugin's hook did. The page is still alive and may send one
        // more edit, so the note stays attached. Nothing may touch tauri after
        // the cleanup.
        .on_before_exit(move || {
            exiting.state::<AppState>().editor.save_attached();
            exiting.cleanup_before_exit();
        })
        .build()
        .map_err(|error| error.to_string())?
        .check()
        .await
        .map_err(|error| error.to_string())?;
    let summary = update.as_ref().map(|update| UpdateSummary {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        notes: update.body.clone().filter(|body| !body.is_empty()),
    });
    // Every check replaces it, so a retracted release leaves nothing to install.
    *state
        .update
        .update
        .lock()
        .map_err(|_| "update state poisoned".to_owned())? = update;
    Ok(summary)
}

/// Whether an install is under way. A page reloaded during one starts in it,
/// so it keeps the title read-only and offers no second install.
#[tauri::command]
pub(crate) fn app_update_installing(state: State<'_, AppState>) -> bool {
    state.update.installing.load(Ordering::SeqCst)
}

#[tauri::command]
pub(crate) async fn app_update_install(
    app: AppHandle,
    state: State<'_, AppState>,
    on_progress: Channel<InstallProgress>,
) -> Result<(), String> {
    let checked = &state.update;
    checked
        .install_once(async {
            let update = checked
                .update
                .lock()
                .map_err(|_| "update state poisoned".to_owned())?
                .clone()
                .ok_or_else(|| "no update to install; check for updates first".to_owned())?;
            let mut received = 0;
            // Verifies the signature once, after the download. On Windows a
            // successful install never returns: the installer takes over and the
            // hook above saves first.
            update
                .download_and_install(
                    |chunk_length, total| {
                        received += chunk_length as u64;
                        let _ = on_progress.send(InstallProgress::Downloading { received, total });
                    },
                    || {
                        let _ = on_progress.send(InstallProgress::Downloaded);
                    },
                )
                .await
                .map_err(|error| error.to_string())
        })
        .await?;
    // macOS and Linux swapped the app in place. Restart through the event loop,
    // so `RunEvent::Exit` saves the open note.
    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    //! Tests for updater capability policy and the shapes the page reads.
    use super::*;
    use serde_json::{json, to_value};

    /// `src/lib/platform/tauri/updater.ts` parses exactly these.
    #[test]
    fn wire_shapes_match_the_page() {
        let summary = UpdateSummary {
            version: "1.6.0".into(),
            current_version: "1.5.4".into(),
            notes: None,
        };
        assert_eq!(
            to_value(summary).unwrap(),
            json!({ "version": "1.6.0", "currentVersion": "1.5.4" })
        );
        assert_eq!(
            to_value(InstallProgress::Downloading {
                received: 40,
                total: None
            })
            .unwrap(),
            json!({ "event": "downloading", "received": 40, "total": null })
        );
        assert_eq!(
            to_value(InstallProgress::Downloaded).unwrap(),
            json!({ "event": "downloaded" })
        );
    }

    #[test]
    fn one_install_at_a_time_until_it_fails() {
        let checked = CheckedUpdate::default();
        let refused = Err("an update is already installing".to_owned());
        tauri::async_runtime::block_on(async {
            let failed = checked
                .install_once(async {
                    assert_eq!(checked.install_once(async { Ok(()) }).await, refused);
                    Err("download failed".to_owned())
                })
                .await;
            assert_eq!(failed, Err("download failed".to_owned()));
            assert_eq!(checked.install_once(async { Ok(()) }).await, Ok(()));
            assert_eq!(checked.install_once(async { Ok(()) }).await, refused);
        });
    }

    #[test]
    fn support_matches_packaging_model() {
        assert!(self_update_supported("linux", true));
        assert!(!self_update_supported("linux", false));
        assert!(self_update_supported("macos", false));
        assert!(self_update_supported("windows", false));
        assert!(!self_update_supported("android", true));
    }
}
