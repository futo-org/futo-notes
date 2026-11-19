//! macOS: the WKWebView's own print operation, saved to a file instead of sent to a
//! printer. `printOperationWithPrintInfo:` (macOS 11+) paginates the page through
//! WebKit's print layout, so the PDF has real pages and selectable text; `createPDF`
//! would give one tall page.
//!
//! WebKit draws the printed pages in its web content process, which answers through the
//! main run loop, so the job must not block that loop: a synchronous `runOperation` on
//! the main thread never finishes and grows the file without end (measured: 374 MB and
//! still writing). The job runs through `runOperationModalForWindow:…` instead, whose
//! did-run callback calls `done` once AppKit has written the file. With no print or
//! progress panel nothing appears on screen.

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSPrintHeaderAndFooter, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob,
    NSPrintingPaginationMode, NSWindow,
};
use objc2_foundation::{NSCopying, NSNumber, NSObjectProtocol, NSString, NSURL};
use objc2_web_kit::WKWebView;

use super::{Done, PrintJob, PAGE_MARGIN_MM};

/// What the did-run callback needs, carried through the operation's `contextInfo`.
struct Pending {
    done: Done,
    path: PathBuf,
    /// The export made the (empty) file itself, so a failed job removes it again.
    created: bool,
    /// Held until the job ends; AppKit's own hold is not documented.
    _operation: Retained<NSPrintOperation>,
}

impl Pending {
    fn finish(self, success: bool) {
        let result = if !success {
            Err("macOS could not print the note".to_string())
        } else if std::fs::metadata(&self.path).map_or(true, |meta| meta.len() == 0) {
            Err(format!("{} was not written", self.path.display()))
        } else {
            Ok(())
        };
        if result.is_err() && self.created {
            let _ = std::fs::remove_file(&self.path);
        }
        (self.done)(result);
    }
}

define_class!(
    /// Receives `printOperationDidRun:success:contextInfo:`. Stateless: everything per job
    /// rides in `contextInfo`, so one instance serves every export.
    #[unsafe(super(NSObject))]
    #[name = "FutoNotesPdfExportDelegate"]
    struct PrintDelegate;

    impl PrintDelegate {
        #[unsafe(method(printOperationDidRun:success:contextInfo:))]
        fn did_run(&self, _operation: &NSPrintOperation, success: Bool, context: *mut c_void) {
            // SAFETY: `context` is the `Box<Pending>` leaked in `print`, and AppKit calls
            // this selector exactly once per operation.
            let pending = unsafe { Box::from_raw(context.cast::<Pending>()) };
            pending.finish(success.as_bool());
        }
    }
);

impl PrintDelegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

thread_local! {
    /// AppKit does not retain the modal delegate, so it lives for the process.
    static DELEGATE: Retained<PrintDelegate> = PrintDelegate::new();
}

/// Runs on the main thread (inside `with_webview`). Calls `done` exactly once, from the
/// did-run callback, or right away if the job cannot start.
pub(super) fn print(webview: tauri::webview::PlatformWebview, job: PrintJob, done: Done) {
    if MainThreadMarker::new().is_none() {
        done(Err("PDF export must start on the main thread".into()));
        return;
    }
    // SAFETY: `with_webview` hands over the live WKWebView and its NSWindow, on the main
    // thread, for the duration of this call.
    let (web_view, window) = unsafe {
        (
            &*webview.inner().cast::<WKWebView>(),
            &*webview.ns_window().cast::<NSWindow>(),
        )
    };
    if !web_view.respondsToSelector(sel!(printOperationWithPrintInfo:)) {
        done(Err("PDF export needs macOS 11 or later".into()));
        return;
    }
    let created = match open_for_writing(&job.path) {
        Ok(created) => created,
        Err(reason) => {
            done(Err(reason));
            return;
        }
    };

    let info = print_info(&job);
    // SAFETY: a configured NSPrintInfo, on the main thread.
    let operation = unsafe { web_view.printOperationWithPrintInfo(&info) };
    operation.setShowsPrintPanel(false);
    operation.setShowsProgressPanel(false);
    // The PDF's Title: the job title wins over the page's document.title.
    operation.setJobTitle(Some(&NSString::from_str(&job.title)));

    let pending = Pending {
        done,
        path: job.path,
        created,
        _operation: operation.clone(),
    };
    let context = Box::into_raw(Box::new(pending));
    DELEGATE.with(|delegate| {
        // SAFETY: the delegate implements the selector with the documented signature, and
        // `context` is reclaimed exactly once, in that callback.
        unsafe {
            operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                window,
                Some(delegate.as_ref()),
                Some(sel!(printOperationDidRun:success:contextInfo:)),
                context.cast(),
            );
        }
    });
}

/// Opens the destination for writing before anything prints: when AppKit's job cannot
/// write the file it puts its own alert window on screen, and the reason never reaches
/// the caller. Refused here, the reason is the OS's own (a missing folder, no
/// permission). `Ok(true)` when this made the file, so a failed job can remove it.
fn open_for_writing(path: &Path) -> Result<bool, String> {
    let refused = |error: std::io::Error| format!("could not write {}: {error}", path.display());
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => OpenOptions::new()
            .write(true)
            .open(path)
            .map(|_| false)
            .map_err(refused),
        Err(error) => Err(refused(error)),
    }
}

/// A copy of the shared print info (the system's default paper size, Letter or A4 by
/// region) with the export's margins, saving to `job.path` with no header or footer. The
/// shared one is left untouched.
fn print_info(job: &PrintJob) -> Retained<NSPrintInfo> {
    let info = NSPrintInfo::sharedPrintInfo().copy();
    // SAFETY: NSPrintSaveJob is a valid job disposition.
    info.setJobDisposition(unsafe { NSPrintSaveJob });
    let margin = PAGE_MARGIN_MM / 25.4 * 72.0;
    info.setTopMargin(margin);
    info.setBottomMargin(margin);
    info.setLeftMargin(margin);
    info.setRightMargin(margin);
    info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
    info.setVerticalPagination(NSPrintingPaginationMode::Automatic);
    info.setHorizontallyCentered(false);
    info.setVerticallyCentered(false);
    let url = NSURL::fileURLWithPath(&NSString::from_str(&job.path.to_string_lossy()));
    let no = NSNumber::new_bool(false);
    // SAFETY: the dictionary holds NSPrintInfo attributes; NSPrintJobSavingURL takes an
    // NSURL and NSPrintHeaderAndFooter an NSNumber BOOL.
    unsafe {
        let dictionary = info.dictionary();
        dictionary.insert(NSPrintJobSavingURL, url.as_ref() as &AnyObject);
        dictionary.insert(NSPrintHeaderAndFooter, no.as_ref() as &AnyObject);
    }
    info
}
