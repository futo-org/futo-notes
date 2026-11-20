//! WebKitGTK: a `WebKitPrintOperation` printed without its dialog to GTK's "Print to File"
//! printer, which writes a PDF at the output URI. WebKit's web process looks the printer up by
//! name among GTK's printers, and GTK names that one in the user's language, so the name is
//! GTK's own translation of it.

use std::cell::RefCell;
use std::rc::Rc;

use webkit2gtk::{PrintOperation, PrintOperationExt};

use super::{Done, PdfExportError, PrintJob, Reason, PAGE_MARGIN_MM};

/// Runs on the main thread (inside `with_webview`). Calls `done` exactly once.
pub(super) fn print(webview: tauri::webview::PlatformWebview, job: PrintJob, done: Done) {
    // The path is the export's own file, checked free of NUL before it got here (jobs.rs).
    let uri = match glib::filename_to_uri(&job.path, None) {
        Ok(uri) => uri,
        Err(error) => {
            return done(Err(PdfExportError::new(
                Reason::WriteFailed,
                Some(error.to_string()),
            )))
        }
    };

    let settings = gtk::PrintSettings::new();
    settings.set_printer(&glib::dgettext(Some("gtk30"), "Print to File"));
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_FILE_FORMAT, Some("pdf"));
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_URI, Some(&uri));
    // The job is named after the note. The PDF's own title is the page's, which the page sets
    // to the note's for the print (src/lib/platform/tauri/exportPdf.ts).
    settings.set("job-name", Some(&job.title));

    // The locale's paper (Letter in the US, A4 elsewhere), at the shared margins.
    let page = gtk::PageSetup::new();
    page.set_paper_size(&gtk::PaperSize::new(None));
    page.set_top_margin(PAGE_MARGIN_MM, gtk::Unit::Mm);
    page.set_bottom_margin(PAGE_MARGIN_MM, gtk::Unit::Mm);
    page.set_left_margin(PAGE_MARGIN_MM, gtk::Unit::Mm);
    page.set_right_margin(PAGE_MARGIN_MM, gtk::Unit::Mm);

    let operation = PrintOperation::new(&webview.inner());
    operation.set_print_settings(&settings);
    operation.set_page_setup(&page);

    // `failed` is emitted before `finished`, which always follows: `finished` answers.
    let failure: Rc<RefCell<Option<String>>> = Rc::default();
    let failed = failure.clone();
    operation.connect_failed(move |_, error| {
        failed.replace(Some(error.message().to_string()));
    });
    let done = RefCell::new(Some(done));
    operation.connect_finished(move |_| {
        if let Some(done) = done.take() {
            done(match failure.take() {
                Some(detail) => Err(PdfExportError::new(Reason::PrintFailed, Some(detail))),
                None => Ok(()),
            });
        }
    });
    operation.print();
}

/// A print the export stopped waiting for: WebKitGTK's operation holds itself and still
/// answers through `finished`, which the export turns into removing its file.
pub(super) fn abandon(_job: u64) {}
