//! "Export to PDF…" in the note menu: the main web view prints the open note to a PDF
//! file through the web engine's own print path, so the PDF is drawn by the same engine
//! and stylesheet as the note (the print-only rules live with the desktop editor's CSS).
//! Tauri 2.12 / wry 0.57 have no print-to-PDF, so each OS reaches its native API through
//! `with_webview`: WebKitGTK's print operation (Linux), WebView2's `PrintToPdf`
//! (Windows), and an `NSPrintOperation` that saves to a file (macOS). No print dialog is
//! shown; the page already asked where to save.

#[cfg(target_os = "linux")]
mod blank_print;
#[cfg(target_os = "linux")]
mod link_annotations;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

use std::path::PathBuf;
use std::time::Duration;

/// Each page's margin on every side, on every OS's paper (the locale's default size).
pub(crate) const PAGE_MARGIN_MM: f64 = 18.0;

/// How long a print job may take before the export gives up and says so.
const PRINT_TIMEOUT: Duration = Duration::from_secs(120);

/// Called exactly once, from any thread, when the native print job has written the file
/// (`Ok`) or failed (`Err` with a reason a person can read in the failure toast).
pub(crate) type Done = Box<dyn FnOnce(Result<(), String>) + Send + 'static>;

/// What one export asks of the platform printer.
pub(crate) struct PrintJob {
    /// Absolute destination, chosen in the save dialog (or the agent's `ExportNoteToPdf`).
    pub path: PathBuf,
    /// The note title, written as the PDF's document title.
    pub title: String,
}

/// How a print ended that did not fail: the PDF is written, or (Linux) WebKitGTK drew nothing
/// on any page and the file was removed (`blank_print.rs`), so the page can get ready and
/// print again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Printed {
    Written,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Blank,
}

/// A web link the page printed, in document order: the text it shows and where it goes.
/// WebView2 and WKWebView write a link annotation for every printed anchor themselves;
/// WebKitGTK writes none, so on Linux these are found in the written PDF and linked there
/// (`link_annotations.rs`).
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrintedLink {
    pub text: String,
    pub url: String,
    /// The text printed just before it in its line (a few words, or none), whitespace where it
    /// reaches the line's start: the link is found where it stands, not where the same words
    /// were printed earlier.
    #[serde(default)]
    pub before: String,
    /// The text printed just after it, whitespace where it reaches the line's end.
    #[serde(default)]
    pub after: String,
}

/// Prints the main web view to `path` as a paginated PDF. The page must already be in
/// its print-ready state (every picture loaded); the print stylesheet does the rest.
/// `links` are the web links it printed (none when left out). Answers `Blank` when the
/// print drew nothing (no file is left); the caller decides whether to print again.
#[tauri::command]
pub(crate) async fn export_note_pdf(
    window: tauri::WebviewWindow,
    path: String,
    title: String,
    links: Option<Vec<PrintedLink>>,
) -> Result<Printed, String> {
    let job = PrintJob {
        path: PathBuf::from(path),
        title,
    };
    if !job.path.is_absolute() {
        return Err(format!("{} is not an absolute path", job.path.display()));
    }
    #[cfg(target_os = "linux")]
    let written = job.path.clone();
    #[cfg(not(target_os = "linux"))]
    let _ = links;
    crate::background_tasks::blocking(move || {
        let (sender, receiver) = std::sync::mpsc::channel();
        window
            .with_webview(move |webview| {
                platform::print(
                    webview,
                    job,
                    Box::new(move |result| {
                        sender.send(result).ok();
                    }),
                );
            })
            .map_err(|error| error.to_string())?;
        receiver
            .recv_timeout(PRINT_TIMEOUT)
            .map_err(|_| "the print job did not finish within 120 s".to_string())??;
        #[cfg(target_os = "linux")]
        {
            if blank_print::remove_if_blank(&written)? {
                return Ok(Printed::Blank);
            }
            link_annotations::add_to_file(&written, &links.unwrap_or_default());
        }
        Ok(Printed::Written)
    })
    .await
}
