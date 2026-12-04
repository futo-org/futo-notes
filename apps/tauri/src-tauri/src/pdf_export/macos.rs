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
//!
//! The operation and the job's `done` live in a main-thread registry keyed by the job id,
//! which is all the callback carries: AppKit may call it on WebKit's printing thread, and
//! AppKit objects are released on the main thread only, so the callback posts the id back to
//! the main queue, where the entry is taken once. One operation runs at a time: AppKit throws
//! (and aborts the app) when a second print operation starts while one is current.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSPrintHeaderAndFooter, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob,
    NSPrintingPaginationMode, NSWindow,
};
use objc2_foundation::{NSCopying, NSNumber, NSObjectProtocol, NSString, NSURL};
use objc2_web_kit::WKWebView;

use super::{Done, PdfExportError, PrintJob, Reason, PAGE_MARGIN_MM};

/// A print AppKit is running.
struct Running {
    done: Done,
    /// Held until the job ends or the export stops waiting; AppKit's own hold is not
    /// documented.
    operation: Option<Retained<NSPrintOperation>>,
}

thread_local! {
    /// Main thread only: the prints AppKit is running, by job id.
    static RUNNING: RefCell<HashMap<u64, Running>> = RefCell::new(HashMap::new());
}

define_class!(
    /// Receives `printOperationDidRun:success:contextInfo:`. Stateless: the job id rides in
    /// `contextInfo`, so one instance serves every export.
    #[unsafe(super(NSObject))]
    #[name = "FutoNotesPdfExportDelegate"]
    struct PrintDelegate;

    impl PrintDelegate {
        #[unsafe(method(printOperationDidRun:success:contextInfo:))]
        fn did_run(&self, _operation: &NSPrintOperation, success: Bool, context: *mut c_void) {
            let job = context as usize as u64;
            let success = success.as_bool();
            if MainThreadMarker::new().is_some() {
                finish(job, success);
            } else {
                dispatch2::DispatchQueue::main().exec_async(move || finish(job, success));
            }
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

/// On the main thread: the job's one ending. A second answer for it finds nothing.
fn finish(job: u64, success: bool) {
    let Some(running) = RUNNING.with(|running| running.borrow_mut().remove(&job)) else {
        return;
    };
    drop(running.operation);
    (running.done)(if success {
        Ok(())
    } else {
        Err(PdfExportError::noted(
            Reason::PrintFailed,
            "NSPrintOperation reported the print did not run",
        ))
    });
}

/// On the main thread, when the export stopped waiting: our hold on the operation goes. Its
/// `done` stays until AppKit answers, so a late answer still removes the export's file, and
/// no other print starts while this one can still write.
pub(super) fn abandon(job: u64) {
    RUNNING.with(|running| {
        if let Some(running) = running.borrow_mut().get_mut(&job) {
            running.operation = None;
        }
    });
}

/// Runs on the main thread (inside `with_webview`). Calls `done` exactly once, from the
/// did-run callback, or right away if the job cannot start.
pub(super) fn print(webview: tauri::webview::PlatformWebview, job: PrintJob, done: Done) {
    if MainThreadMarker::new().is_none() {
        return done(Err(PdfExportError::noted(
            Reason::PrintFailed,
            "PDF export must start on the main thread",
        )));
    }
    if RUNNING.with(|running| !running.borrow().is_empty()) {
        return done(Err(PdfExportError::new(Reason::Busy)));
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
        return done(Err(PdfExportError::new(Reason::WebviewTooOld)));
    }

    let info = print_info(&job);
    // WebKit answers nil when the page has no main frame (its web content process exited);
    // objc2-web-kit declares the return nonnull, so it is sent by hand as nullable.
    // SAFETY: a configured NSPrintInfo, on the main thread; the selector takes one object
    // and returns an autoreleased NSPrintOperation or nil.
    let operation: Option<Retained<NSPrintOperation>> =
        unsafe { msg_send![web_view, printOperationWithPrintInfo: &*info] };
    let Some(operation) = operation else {
        return done(Err(PdfExportError::noted(
            Reason::PrintFailed,
            "WebKit has no print operation for the page",
        )));
    };
    operation.setShowsPrintPanel(false);
    operation.setShowsProgressPanel(false);
    // The PDF's Title: the job title wins over the page's document.title.
    operation.setJobTitle(Some(&NSString::from_str(&job.title)));

    RUNNING.with(|running| {
        running.borrow_mut().insert(
            job.job,
            Running {
                done,
                operation: Some(operation.clone()),
            },
        )
    });
    DELEGATE.with(|delegate| {
        // SAFETY: the delegate implements the selector with the documented signature, and
        // `contextInfo` is the job id, not a pointer.
        unsafe {
            operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                window,
                Some(delegate.as_ref()),
                Some(sel!(printOperationDidRun:success:contextInfo:)),
                job.job as usize as *mut c_void,
            );
        }
    });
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
