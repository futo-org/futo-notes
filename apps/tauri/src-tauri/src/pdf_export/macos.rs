//! PLACEHOLDER — replaced by the AppKit/WKWebView backend.

use super::{Done, PrintJob};

/// Runs on the main thread (inside `with_webview`). Must call `done` exactly once.
pub(super) fn print(_webview: tauri::webview::PlatformWebview, _job: PrintJob, done: Done) {
    done(Err("PDF export is not implemented on this platform yet".into()));
}
