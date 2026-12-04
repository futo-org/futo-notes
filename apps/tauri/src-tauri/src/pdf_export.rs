//! "Export to PDF…" in the note menu: the main web view prints the open note to a PDF
//! file through the web engine's own print path, so the PDF is drawn by the same engine
//! and stylesheet as the note (the print-only rules live with the desktop editor's CSS).
//! Tauri 2.12 / wry 0.57 have no print-to-PDF, so each OS reaches its native API through
//! `with_webview`: WebKitGTK's print operation (Linux), WebView2's `PrintToPdf`
//! (Windows), and an `NSPrintOperation` that saves to a file (macOS). No print dialog is
//! shown; the page already asked where to save.
//!
//! An export asks `note_pdf_export_ready` before its save dialog (a window whose last print
//! has not answered is busy), and `note_pdf_destination` as the dialog closes (which file is
//! there: the only one it may replace). Then `export_note_pdf` prints into a private,
//! owner-only file in a hidden folder (`jobs.rs`), the page checks the note it printed is
//! still open and calls `publish_note_pdf` (which moves the file onto the destination in one
//! step) or `discard_note_pdf`. A file already at the destination is never destroyed or partly
//! written.

#[cfg(target_os = "linux")]
mod blank_print;
mod jobs;
#[cfg(target_os = "linux")]
mod link_annotations;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod readable;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) use jobs::{Done, FileIdentity, PdfJobs, Printed};

/// Each page's margin on every side, on every OS's paper (the locale's default size).
pub(crate) const PAGE_MARGIN_MM: f64 = 18.0;

/// How long a print job may take before the export gives up and says so.
const PRINT_TIMEOUT: Duration = Duration::from_secs(120);

/// Why an export failed, for the page to say in the person's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Reason {
    /// Not a path a file can be written at.
    InvalidPath,
    /// A file is at the destination that nobody confirmed replacing: one at a path given
    /// without the save dialog, one made there after the dialog chose a free name, or another
    /// file put in place of the one the dialog asked about.
    Exists,
    /// This window's previous export is still printing.
    Busy,
    /// The web engine is too old to print to PDF (Windows, macOS).
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    WebviewTooOld,
    /// The engine could not print the note.
    PrintFailed,
    /// The file could not be written there.
    WriteFailed,
    /// The engine did not answer in time.
    Timeout,
    /// The engine wrote something that is not a readable PDF.
    InvalidOutput,
}

/// A failed export: its reason, and the OS's or engine's own words when it gave any, which the
/// page shows after the reason as they are. Never the app's own English: what the app has to
/// say about a failure is its reason, and anything more goes to the log (`noted`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct PdfExportError {
    pub reason: Reason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl PdfExportError {
    pub(crate) fn new(reason: Reason) -> Self {
        Self {
            reason,
            detail: None,
        }
    }

    /// `reason`, with the words an OS or engine call failed with.
    pub(crate) fn system(reason: Reason, words: impl std::fmt::Display) -> Self {
        Self {
            reason,
            detail: Some(words.to_string()),
        }
    }

    /// `reason`; `note`, the app's own account of it, goes to the log only.
    pub(crate) fn noted(reason: Reason, note: impl std::fmt::Display) -> Self {
        futo_notes_core::log_to_stderr!("[pdf-export] {reason:?}: {note}");
        Self::new(reason)
    }
}

/// What one export asks of the platform printer.
pub(crate) struct PrintJob {
    /// The export's own private file, beside the destination; the engine prints into it.
    pub path: PathBuf,
    /// The note title, written as the PDF's document title.
    pub title: String,
    /// The export's id (macOS keys its running print operations by it).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub job: u64,
}

/// A web link the page printed, in document order: the text it shows and where it goes.
/// WebKitGTK writes no link annotations, so on Linux these are found in the written PDF and
/// linked there (`link_annotations.rs`).
#[cfg(target_os = "linux")]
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

/// The web links the page sends with a print. WebView2 and WKWebView write a link annotation
/// for every printed anchor themselves, so off Linux the argument is accepted and skipped
/// unread.
#[cfg(target_os = "linux")]
type Links = Vec<PrintedLink>;
#[cfg(not(target_os = "linux"))]
type Links = serde::de::IgnoredAny;

/// Prints the main web view as a paginated PDF into a private file beside `path` (in the
/// app's own runtime folder for a document-portal destination). The page must already be in
/// its print-ready state (every picture loaded); the print stylesheet does the rest. `links`
/// are the web links it printed (none when left out). `replacing`: the file the person
/// confirmed replacing (`note_pdf_destination`); only that very file is ever replaced, and
/// without it no file is, one made since the choice included. Answers the staged job, or
/// `Blank` when the print drew nothing (nothing is left on disk).
#[tauri::command]
pub(crate) async fn export_note_pdf(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::application_state::AppState>,
    path: String,
    title: String,
    links: Option<Links>,
    replacing: Option<FileIdentity>,
) -> Result<Printed, PdfExportError> {
    let destination = jobs::destination(&path)?;
    let request = jobs::Request {
        window: window.label().to_owned(),
        stage_in: stage_in(&destination),
        destination,
        replacing,
        timeout: PRINT_TIMEOUT,
    };
    // GLib's string conversions abort on an embedded NUL; a title never needs one.
    let title = title.replace('\0', "");
    let links = links.unwrap_or_default();
    let jobs = state.pdf_exports.clone();
    crate::background_tasks::blocking(move || {
        let teardown = window.clone();
        Ok(jobs.print(
            request,
            |file, job, done| {
                dispatch(
                    &window,
                    PrintJob {
                        path: file,
                        title,
                        job,
                    },
                    done,
                )
            },
            |job| {
                let _ = teardown.run_on_main_thread(move || platform::abandon(job));
            },
            |file| inspect(file, &links),
        ))
    })
    .await
    .map_err(|detail| PdfExportError::noted(Reason::PrintFailed, detail))?
}

/// Which file is at `path` now (`None`: nothing is), asked as the save dialog closes: the one
/// the dialog asked before replacing, and the only one an export may replace
/// (`export_note_pdf`'s `replacing`).
#[tauri::command]
pub(crate) async fn note_pdf_destination(
    path: String,
) -> Result<Option<FileIdentity>, PdfExportError> {
    let destination = jobs::destination(&path)?;
    crate::background_tasks::blocking(move || {
        Ok(jobs::identity_of(&destination)
            .map_err(|error| PdfExportError::system(Reason::WriteFailed, error)))
    })
    .await
    .map_err(|detail| PdfExportError::noted(Reason::WriteFailed, detail))?
}

/// `Busy` while this window's last print has not answered (a timed-out one included), asked
/// before the save dialog opens, so a retry is told at once rather than after the dialog.
#[tauri::command]
pub(crate) fn note_pdf_export_ready(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::application_state::AppState>,
) -> Result<(), PdfExportError> {
    state.pdf_exports.ready(window.label())
}

/// Where to stage a print for `destination` when not beside it: a document-portal grant
/// (Flatpak) covers the chosen file and files beside it, never a new folder there, so the
/// export's private folder goes in the app's own runtime folder.
fn stage_in(destination: &Path) -> Option<PathBuf> {
    on_document_portal(destination).then(private_runtime_folder)
}

/// The path as given (the save dialog's answer) or its folder resolved is on the document
/// portal's mount.
fn on_document_portal(destination: &Path) -> bool {
    crate::portal_vault::is_portal_path(destination)
        || destination
            .parent()
            .and_then(|folder| folder.canonicalize().ok())
            .is_some_and(|folder| crate::portal_vault::is_portal_path(&folder))
}

/// `$XDG_RUNTIME_DIR` (the user's own, 0700), else the temp folder; the export's folder in it
/// is owner-only either way.
fn private_runtime_folder() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute() && folder.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

/// Where a published PDF went.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Published {
    /// Its folder, when outside the vault: where the next save dialog may open. Never the
    /// vault's, where a PDF would join the notes and sync.
    pub folder: Option<String>,
}

/// Moves the staged `job` onto its destination in one step (see `export_note_pdf`).
#[tauri::command]
pub(crate) async fn publish_note_pdf(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::application_state::AppState>,
    job: u64,
) -> Result<Published, PdfExportError> {
    let jobs = state.pdf_exports.clone();
    let vault = crate::vault_location::root(tauri::Manager::app_handle(&window)).ok();
    let label = window.label().to_owned();
    crate::background_tasks::blocking(move || {
        Ok(jobs.publish(&label, job).map(|destination| Published {
            folder: folder_outside(&destination, vault.as_deref()),
        }))
    })
    .await
    .map_err(|detail| PdfExportError::noted(Reason::WriteFailed, detail))?
}

/// Removes the staged `job`'s file; its destination is left as it was.
#[tauri::command]
pub(crate) async fn discard_note_pdf(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::application_state::AppState>,
    job: u64,
) -> Result<(), String> {
    let jobs = state.pdf_exports.clone();
    let label = window.label().to_owned();
    crate::background_tasks::blocking(move || {
        jobs.discard(&label, job);
        Ok(())
    })
    .await
}

fn dispatch(window: &tauri::WebviewWindow, job: PrintJob, done: Done) {
    // Refused, the closure (and `done` in it) is dropped, which answers a failure.
    let _ = window.with_webview(move |webview| platform::print(webview, job, done));
}

/// Every OS: output that is not a readable PDF with a page fails the export
/// (`readable.rs`). Linux: a blank print is reported so the page can print again; a drawn
/// one gets the link annotations WebKitGTK leaves out.
#[cfg(target_os = "linux")]
fn inspect(file: &Path, links: &[PrintedLink]) -> Result<jobs::Inspected, PdfExportError> {
    use blank_print::Drawing;
    let bytes = std::fs::read(file)
        .map_err(|error| PdfExportError::system(Reason::InvalidOutput, error))?;
    match blank_print::classify(&bytes) {
        Drawing::Invalid(detail) => Err(PdfExportError::noted(Reason::InvalidOutput, detail)),
        Drawing::Blank => {
            futo_notes_core::log_to_stderr!("[pdf-export] WebKitGTK printed every page blank");
            Ok(jobs::Inspected::Blank)
        }
        Drawing::Drawn => {
            link_annotations::add_to_file(file, links);
            Ok(jobs::Inspected::Drawn)
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn inspect(file: &Path, _links: &Links) -> Result<jobs::Inspected, PdfExportError> {
    let bytes = std::fs::read(file)
        .map_err(|error| PdfExportError::system(Reason::InvalidOutput, error))?;
    readable::document(&bytes)
        .map_err(|detail| PdfExportError::noted(Reason::InvalidOutput, detail))?;
    Ok(jobs::Inspected::Drawn)
}

/// `destination`'s folder, unless it is the vault or inside it (both resolved, so a symlink
/// or another spelling of the vault is caught), or cannot be resolved.
fn folder_outside(destination: &Path, vault: Option<&Path>) -> Option<String> {
    let folder = destination.parent()?.canonicalize().ok()?;
    if let Some(vault) = vault {
        let vault = vault.canonicalize().ok()?;
        if folder.starts_with(&vault) {
            return None;
        }
    }
    Some(folder.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_in_the_vault_is_never_remembered() {
        let root = std::env::temp_dir().join(format!("futo-pdf-folder-{}", std::process::id()));
        let vault = root.join("vault");
        let inside = vault.join("Projects");
        let outside = root.join("Exports");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        assert_eq!(folder_outside(&vault.join("a.pdf"), Some(&vault)), None);
        assert_eq!(folder_outside(&inside.join("a.pdf"), Some(&vault)), None);
        assert_eq!(
            folder_outside(&outside.join("a.pdf"), Some(&vault)),
            Some(
                outside
                    .canonicalize()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            )
        );
        #[cfg(unix)]
        {
            let alias = root.join("alias");
            std::os::unix::fs::symlink(&vault, &alias).unwrap();
            assert_eq!(folder_outside(&alias.join("a.pdf"), Some(&vault)), None);
        }
        assert_eq!(folder_outside(&root.join("gone/a.pdf"), Some(&vault)), None);

        std::fs::remove_dir_all(&root).unwrap();
    }
}
