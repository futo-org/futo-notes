//! Desktop self-update: the capability policy and the one check → download →
//! install → restart workflow. Every exit saves the open note first:
//! `RunEvent::Exit` (`EditorHostState::close_all`) after a restart, and the
//! Windows installer's before-exit hook (`EditorHostState::save_attached`).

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
pub(crate) struct CheckedUpdate(Mutex<Option<Update>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateSummary {
    version: String,
    current_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
}

/// The plugin's own download events, so the page renders progress as before.
#[derive(Clone, Serialize)]
#[serde(tag = "event", content = "data")]
pub(crate) enum DownloadEvent {
    #[serde(rename_all = "camelCase")]
    Started {
        content_length: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Progress {
        chunk_length: usize,
    },
    Finished,
}

#[tauri::command]
pub(crate) async fn app_update_check(
    app: AppHandle,
    state: State<'_, AppState>,
    timeout_ms: u64,
) -> Result<Option<UpdateSummary>, String> {
    let exiting = app.clone();
    let update = app
        .updater_builder()
        .timeout(Duration::from_millis(timeout_ms))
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
        .0
        .lock()
        .map_err(|_| "update state poisoned".to_owned())? = update;
    Ok(summary)
}

#[tauri::command]
pub(crate) async fn app_update_install(
    app: AppHandle,
    state: State<'_, AppState>,
    on_event: Channel<DownloadEvent>,
) -> Result<(), String> {
    let update = state
        .update
        .0
        .lock()
        .map_err(|_| "update state poisoned".to_owned())?
        .clone()
        .ok_or_else(|| "no update to install; check for updates first".to_owned())?;
    let mut started = false;
    let bytes = update
        .download(
            |chunk_length, content_length| {
                if !started {
                    started = true;
                    let _ = on_event.send(DownloadEvent::Started { content_length });
                }
                let _ = on_event.send(DownloadEvent::Progress { chunk_length });
            },
            || {
                let _ = on_event.send(DownloadEvent::Finished);
            },
        )
        .await
        .map_err(|error| error.to_string())?;
    // On Windows a successful install never returns: the installer takes over
    // and the hook above saves first.
    update.install(bytes).map_err(|error| error.to_string())?;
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
            to_value(DownloadEvent::Started {
                content_length: Some(100)
            })
            .unwrap(),
            json!({ "event": "Started", "data": { "contentLength": 100 } })
        );
        assert_eq!(
            to_value(DownloadEvent::Progress { chunk_length: 40 }).unwrap(),
            json!({ "event": "Progress", "data": { "chunkLength": 40 } })
        );
        assert_eq!(
            to_value(DownloadEvent::Finished).unwrap(),
            json!({ "event": "Finished" })
        );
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
