//! Show the main window only once it has something to show.
//!
//! The window config declares `"visible": false`. A WKWebView paints its own
//! opaque white until the page's first frame, so a visible-from-birth window
//! flashes white on every launch — measured at ~9 consecutive captured frames
//! on this app — and the flash is at its worst in dark mode, where it is the
//! first thing the user sees. Tauri's `backgroundColor` window option does NOT
//! fix it on macOS: killing the webview's own background needs the private
//! `drawsBackground` key, which wry only touches under its `transparent`
//! feature (tauri's `macOSPrivateApi`). Not shipping a private API for this.
//!
//! So the window is revealed instead of repainted. The frontend calls
//! `window_reveal` after its first paint (src/lib/platform revealAppWindow), and
//! this module guarantees the window appears regardless: a webview that never
//! renders — a JS error before first paint, a dev server that is not up yet —
//! must never leave the user with an application that has no window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::Manager;

/// How long the frontend gets to reveal the window before we do it for it.
/// Generous on purpose: this is a safety net, not a schedule.
const REVEAL_FALLBACK: Duration = Duration::from_secs(3);

static REVEALED: AtomicBool = AtomicBool::new(false);

/// Shows the hidden window and, in a release build, brings it to the front.
///
/// A launch from the Dock, Finder or Start menu is activated by the OS; a
/// relaunch after an update may not be, and `show` alone then leaves the window
/// behind the app the user is in. Only the first call reveals and focuses: by a
/// later one (the fallback, a frontend that painted after it, a reload) the user
/// may have moved on or minimized the window, so it does nothing. Visibility can't
/// tell: macOS reports a minimized window as not visible. Debug builds skip the
/// focus request, so a dev app an agent launches comes to the front only as far
/// as its launch does. On Linux a reveal from the frontend drops the focus; see
/// the Gap in docs/spec/nav/desktop-shell.md.
#[tauri::command]
pub(crate) fn window_reveal(window: tauri::WebviewWindow) {
    if REVEALED.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = window.show();
    if !cfg!(debug_assertions) {
        let _ = window.set_focus();
    }
}

pub(crate) fn install(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let app = app.clone();
    crate::background_tasks::spawn("futo-window-reveal", move || {
        std::thread::sleep(REVEAL_FALLBACK);
        if let Some(window) = app.get_webview_window("main") {
            window_reveal(window);
        }
    })?;
    Ok(())
}
