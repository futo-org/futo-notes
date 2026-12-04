//! Windows: WebView2's own `PrintToPdf` on the window's web view, with print settings that
//! drop the browser's header and footer and keep backgrounds. Needs a WebView2 runtime
//! from 2021 or later (`ICoreWebView2_7`); Windows 11 ships one.
//!
//! WebView2 writes the page's `document.title` as the PDF's title and has no setting
//! for it (`HeaderTitle` only labels the header, which is off); the page sets
//! `document.title` to the note title before it asks for the export.

use std::path::Path;
use std::sync::{Arc, Mutex};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Environment6, ICoreWebView2PrintSettings, ICoreWebView2_2, ICoreWebView2_7,
};
use webview2_com::PrintToPdfCompletedHandler;
use windows_core::{Interface, HSTRING};

use super::{Done, PdfExportError, PrintJob, Reason, PAGE_MARGIN_MM};

/// Runs on the main thread (inside `with_webview`). Must call `done` exactly once.
pub(super) fn print(webview: tauri::webview::PlatformWebview, job: PrintJob, done: Done) {
    // The title reaches the PDF as the page's own document.title (see the module doc).
    let PrintJob {
        path,
        title: _title,
        job: _job,
    } = job;
    // The completion handler and the synchronous failure path share `done`; whichever
    // runs takes it, so it is called once even if WebView2 both refuses and calls back.
    let done = Arc::new(Mutex::new(Some(done)));
    let finish = {
        let done = Arc::clone(&done);
        move |result: Result<(), PdfExportError>| {
            let taken = done.lock().ok().and_then(|mut slot| slot.take());
            if let Some(done) = taken {
                done(result);
            }
        }
    };
    let on_complete = finish.clone();
    let handler = PrintToPdfCompletedHandler::create(Box::new(move |result, written| {
        on_complete(match result {
            Err(error) => Err(PdfExportError::system(Reason::PrintFailed, error)),
            Ok(()) if !written => Err(PdfExportError::new(Reason::WriteFailed)),
            Ok(()) => Ok(()),
        });
        Ok(())
    }));
    // WebView2 calls the handler back on this (UI) thread's message loop.
    if let Err(reason) = start(&webview, &path, &handler) {
        finish(Err(reason));
    }
}

/// Builds the print settings and starts the print; WebView2 reports through `handler`.
/// Every COM call here is on the live controller's web view, on the UI thread
/// `with_webview` runs on, which is what WebView2 requires.
fn start(
    webview: &tauri::webview::PlatformWebview,
    path: &Path,
    handler: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2PrintToPdfCompletedHandler,
) -> Result<(), PdfExportError> {
    // WebView2's error carries Windows' own words; which step failed goes to the log.
    let failed = |step: &str, error: windows_core::Error| {
        futo_notes_core::log_to_stderr!("[pdf-export] WebView2 {step}: {error}");
        PdfExportError::system(Reason::PrintFailed, error)
    };
    // SAFETY: see above.
    let core = unsafe { webview.controller().CoreWebView2() }
        .map_err(|error| failed("web view is gone", error))?;
    let printer = core
        .cast::<ICoreWebView2_7>()
        .map_err(|_| PdfExportError::new(Reason::WebviewTooOld))?;
    let settings = settings(&core).map_err(|error| failed("refused the print settings", error))?;
    // SAFETY: see above; WebView2 takes its own references to `settings` and `handler`
    // and holds them until the print completes.
    unsafe { printer.PrintToPdf(&HSTRING::from(path), &settings, handler) }
        .map_err(|error| failed("could not start the PDF print", error))
}

/// A print the export stopped waiting for: WebView2 still calls its handler, which the export
/// turns into removing its file.
pub(super) fn abandon(_job: u64) {}

/// No header or footer (title, URL, date, page numbers), backgrounds on (code blocks,
/// checkboxes), portrait, scale 1, the shared page margin, and the system's default
/// paper size: WebView2 alone would always use US Letter.
fn settings(
    core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
) -> windows_core::Result<ICoreWebView2PrintSettings> {
    // SAFETY: plain getters and setters on live COM objects, on the UI thread.
    unsafe {
        let settings = core
            .cast::<ICoreWebView2_2>()?
            .Environment()?
            .cast::<ICoreWebView2Environment6>()?
            .CreatePrintSettings()?;
        settings.SetShouldPrintHeaderAndFooter(false)?;
        settings.SetShouldPrintBackgrounds(true)?;
        let (width, height) = system_paper_inches();
        settings.SetPageWidth(width)?;
        settings.SetPageHeight(height)?;
        // WebView2's margins are in inches.
        let margin = PAGE_MARGIN_MM / MM_PER_INCH;
        settings.SetMarginTop(margin)?;
        settings.SetMarginBottom(margin)?;
        settings.SetMarginLeft(margin)?;
        settings.SetMarginRight(margin)?;
        Ok(settings)
    }
}

const MM_PER_INCH: f64 = 25.4;

/// The user locale's default paper size (Control Panel > Region), in inches: what a
/// Windows printer defaults to. Letter where the locale says so or cannot be read.
fn system_paper_inches() -> (f64, f64) {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IPAPERSIZE, LOCALE_RETURN_NUMBER};
    // LOCALE_RETURN_NUMBER writes the number as one u32 into two UTF-16 units.
    let mut number = [0u16; 2];
    // SAFETY: a null name is LOCALE_NAME_USER_DEFAULT; the buffer is two units long.
    let written = unsafe {
        GetLocaleInfoEx(
            windows_core::PCWSTR::null(),
            LOCALE_IPAPERSIZE | LOCALE_RETURN_NUMBER,
            Some(&mut number),
        )
    };
    let paper = if written == 2 {
        u32::from(number[0]) | (u32::from(number[1]) << 16)
    } else {
        1
    };
    paper_inches(paper)
}

/// DMPAPER_* codes the locale setting can hold: 1 Letter, 5 Legal, 8 A3, 9 A4.
fn paper_inches(paper: u32) -> (f64, f64) {
    match paper {
        5 => (8.5, 14.0),
        8 => (297.0 / MM_PER_INCH, 420.0 / MM_PER_INCH),
        9 => (210.0 / MM_PER_INCH, 297.0 / MM_PER_INCH),
        _ => (8.5, 11.0),
    }
}
