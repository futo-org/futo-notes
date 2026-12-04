//! The export's private file against a fake engine: what is left on disk is the outcome.

use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

const OLD: &[u8] = b"%PDF-1.7 the PDF that was already there";
const NEW: &[u8] = b"%PDF-1.7 the note just printed";
const BLANK: &[u8] = b"%PDF-1.7 blank";

mod installing;

static FOLDERS: AtomicU32 = AtomicU32::new(0);

/// A new folder in `parent` that this test made, never one that was there before (so removing
/// it removes only what the test put there).
fn own_folder(parent: &Path, prefix: &str) -> PathBuf {
    loop {
        let folder = parent.join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            FOLDERS.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::create_dir(&folder) {
            Ok(()) => return folder,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("cannot make {}: {error}", folder.display()),
        }
    }
}

/// A folder holding `Roadmap.pdf` from before the export.
fn folder() -> (PathBuf, PathBuf) {
    let folder = own_folder(&std::env::temp_dir(), "futo-pdf-jobs");
    let destination = folder.join("Roadmap.pdf");
    std::fs::write(&destination, OLD).unwrap();
    (folder, destination)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// An export to `destination`; `replace`: the person confirmed replacing the file there now
/// (the save dialog closing on it).
fn request(destination: &Path, replace: bool) -> Request {
    Request {
        window: "main".into(),
        destination: destination.to_owned(),
        replacing: if replace {
            identity_of(destination).unwrap()
        } else {
            None
        },
        stage_in: None,
        timeout: Duration::from_secs(5),
    }
}

/// A fake engine that writes `bytes` into the job's file and answers at once.
fn writes(bytes: &'static [u8]) -> impl FnOnce(PathBuf, u64, Done) {
    move |file, _, done| {
        std::fs::write(file, bytes).unwrap();
        done(Ok(()));
    }
}

/// The fake platform look: a file holding `BLANK` printed blank.
fn inspect(file: &Path) -> Result<Inspected, PdfExportError> {
    Ok(if std::fs::read(file).unwrap() == BLANK {
        Inspected::Blank
    } else {
        Inspected::Drawn
    })
}

fn print(
    jobs: &PdfJobs,
    request: Request,
    dispatch: impl FnOnce(PathBuf, u64, Done),
) -> Result<Printed, PdfExportError> {
    jobs.print(request, dispatch, |_| {}, inspect)
}

fn staged_job(printed: Result<Printed, PdfExportError>) -> u64 {
    match printed {
        Ok(Printed::Staged { job }) => job,
        other => panic!("expected a staged print, got {other:?}"),
    }
}

#[test]
fn a_file_already_there_survives_a_discarded_export_and_is_replaced_only_on_publish() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();

    // The note changed while it printed: the page discards the export.
    let job = staged_job(print(&jobs, request(&destination, true), writes(NEW)));
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);
    jobs.discard("main", job);
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);

    let job = staged_job(print(&jobs, request(&destination, true), writes(NEW)));
    assert_eq!(jobs.publish("main", job), Ok(destination.clone()));
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert_eq!(std::fs::read(&destination).unwrap(), NEW);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_blank_or_unreadable_print_leaves_the_file_there_alone() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();

    let blank = print(&jobs, request(&destination, true), writes(BLANK));
    assert_eq!(blank, Ok(Printed::Blank));
    // The app's own account of unreadable output is logged, never shown as the system's words.
    let unreadable = print(&jobs, request(&destination, true), writes(b"not a pdf"));
    assert_eq!(unreadable, Err(PdfExportError::new(Reason::InvalidOutput)));
    let empty = print(&jobs, request(&destination, true), writes(b""));
    assert_eq!(empty, Err(PdfExportError::new(Reason::InvalidOutput)));
    let failed = print(&jobs, request(&destination, true), |file, _, done| {
        std::fs::write(file, b"%PDF- half").unwrap();
        done(Err(PdfExportError::new(Reason::PrintFailed)));
    });
    assert_eq!(failed.unwrap_err().reason, Reason::PrintFailed);

    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_engine_that_never_answers_dropping_its_completion_fails_the_print() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    let dropped = print(&jobs, request(&destination, true), |_, _, done| drop(done));
    assert_eq!(dropped.unwrap_err().reason, Reason::PrintFailed);
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_print_that_times_out_cleans_up_when_it_answers_late_and_never_publishes() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    let late: Arc<Mutex<Option<(PathBuf, Done)>>> = Arc::default();
    let held = Arc::clone(&late);
    let mut abandoned = None;
    let mut timing_out = request(&destination, true);
    timing_out.timeout = Duration::from_millis(20);

    let timed_out = jobs.print(
        timing_out,
        move |file, _, done| *held.lock().unwrap() = Some((file, done)),
        |job| abandoned = Some(job),
        inspect,
    );
    assert_eq!(timed_out.unwrap_err().reason, Reason::Timeout);
    assert!(abandoned.is_some());
    assert_eq!(names(&folder), ["Roadmap.pdf"]);

    // The window stays busy while the engine can still write: told before any dialog opens.
    assert_eq!(jobs.ready("main").unwrap_err().reason, Reason::Busy);
    assert_eq!(jobs.ready("other"), Ok(()));
    let busy = print(&jobs, request(&destination, true), writes(NEW));
    assert_eq!(busy.unwrap_err().reason, Reason::Busy);

    // The engine tries to write after all, then answers: its folder is gone, so nothing lands
    // beside the destination, which stays.
    let (file, done) = late.lock().unwrap().take().unwrap();
    assert!(std::fs::write(&file, NEW).is_err());
    done(Ok(()));
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);

    // Then the window may export again.
    assert_eq!(jobs.ready("main"), Ok(()));
    let job = staged_job(print(&jobs, request(&destination, true), writes(NEW)));
    jobs.discard("main", job);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_explicit_path_never_replaces_a_file() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();

    // Already there: refused before anything prints.
    let refused = print(&jobs, request(&destination, false), |_, _, _| {
        panic!("nothing prints over an existing file")
    });
    assert_eq!(refused.unwrap_err().reason, Reason::Exists);

    // Made while it printed: refused at publish, the newcomer kept.
    let fresh = folder.join("Fresh.pdf");
    let job = staged_job(print(&jobs, request(&fresh, false), writes(NEW)));
    std::fs::write(&fresh, OLD).unwrap();
    assert_eq!(
        jobs.publish("main", job).unwrap_err().reason,
        Reason::Exists
    );
    assert_eq!(std::fs::read(&fresh).unwrap(), OLD);
    assert_eq!(names(&folder), ["Fresh.pdf", "Roadmap.pdf"]);

    let other = folder.join("Other.pdf");
    let job = staged_job(print(&jobs, request(&other, false), writes(NEW)));
    assert_eq!(jobs.publish("main", job), Ok(other.clone()));
    assert_eq!(std::fs::read(&other).unwrap(), NEW);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_job_is_published_or_discarded_once_and_only_by_its_window() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    let job = staged_job(print(&jobs, request(&destination, true), writes(NEW)));

    assert_eq!(
        jobs.publish("other", job).unwrap_err().reason,
        Reason::WriteFailed
    );
    jobs.discard("other", job);
    assert_eq!(jobs.publish("main", job), Ok(destination.clone()));
    assert_eq!(
        jobs.publish("main", job).unwrap_err().reason,
        Reason::WriteFailed
    );
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_new_export_removes_the_file_a_reloaded_page_left_staged() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    staged_job(print(&jobs, request(&destination, true), writes(NEW)));
    let job = staged_job(print(&jobs, request(&destination, true), writes(NEW)));
    assert_eq!(names(&folder).len(), 2);
    jobs.discard("main", job);
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_page_that_reloads_takes_its_printed_files_with_it() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    let job = staged_job(print(&jobs, request(&destination, true), writes(NEW)));
    let mut other = request(&folder.join("Other.pdf"), true);
    other.window = "other".into();
    let others = staged_job(print(&jobs, other, writes(NEW)));

    jobs.page_loaded("main");
    assert_eq!(
        names(&folder).len(),
        2,
        "only the reloaded window's file goes"
    );
    assert_eq!(
        jobs.publish("main", job).unwrap_err().reason,
        Reason::WriteFailed
    );
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);
    jobs.discard("other", others);
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_print_that_ends_after_its_page_reloaded_removes_its_file() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    let reloading = jobs.clone();
    let printed = print(&jobs, request(&destination, true), move |file, _, done| {
        std::fs::write(file, NEW).unwrap();
        reloading.page_loaded("main");
        done(Ok(()));
    });
    assert_eq!(printed.unwrap_err().reason, Reason::PrintFailed);
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);

    // The new page exports as usual.
    let job = staged_job(print(&jobs, request(&destination, true), writes(NEW)));
    assert_eq!(jobs.publish("main", job), Ok(destination.clone()));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn exiting_removes_every_private_file_printed_or_printing() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    staged_job(print(&jobs, request(&destination, true), writes(NEW)));

    // Another window's print is still running (it timed out and has not answered).
    let late: Arc<Mutex<Option<(PathBuf, Done)>>> = Arc::default();
    let held = Arc::clone(&late);
    let mut running = request(&folder.join("Other.pdf"), true);
    running.window = "other".into();
    running.timeout = Duration::from_millis(20);
    let timed_out = jobs.print(
        running,
        move |file, _, done| {
            std::fs::write(&file, NEW).unwrap();
            *held.lock().unwrap() = Some((file, done));
        },
        |_| {},
        inspect,
    );
    assert_eq!(timed_out.unwrap_err().reason, Reason::Timeout);
    let (file, done) = late.lock().unwrap().take().unwrap();
    assert!(
        std::fs::write(&file, NEW).is_err(),
        "its folder went at the timeout"
    );
    assert_eq!(names(&folder).len(), 2);

    jobs.discard_all();
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);
    // Its engine answering afterwards finds nothing left to remove.
    done(Ok(()));
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_path_the_engine_cannot_take_is_refused_before_it_prints() {
    for path in ["relative.pdf", "/tmp/a\0b.pdf", "/", ""] {
        assert_eq!(
            destination(path).unwrap_err().reason,
            Reason::InvalidPath,
            "{path:?}"
        );
    }
    #[cfg(unix)]
    assert_eq!(
        destination("/home/me/Roadmap.pdf"),
        Ok(PathBuf::from("/home/me/Roadmap.pdf"))
    );
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[cfg(unix)]
#[test]
fn the_note_stays_owner_only_from_the_print_to_the_published_pdf() {
    use std::os::unix::fs::PermissionsExt;
    let (folder, destination) = folder();
    std::fs::set_permissions(&destination, std::fs::Permissions::from_mode(0o644)).unwrap();
    let jobs = PdfJobs::default();

    // The engine finds an owner-only file in an owner-only folder, then rewrites it the way the
    // Linux link pass does (a new file renamed over it), with the default mode.
    let job = staged_job(print(
        &jobs,
        request(&destination, true),
        |file, _, done| {
            assert_eq!(mode(&file), 0o600, "the staged file");
            assert_eq!(mode(file.parent().unwrap()), 0o700, "its folder");
            let rewritten = file.with_extension("tmp");
            std::fs::write(&rewritten, NEW).unwrap();
            std::fs::set_permissions(&rewritten, std::fs::Permissions::from_mode(0o644)).unwrap();
            std::fs::rename(&rewritten, &file).unwrap();
            done(Ok(()));
        },
    ));
    assert_eq!(jobs.publish("main", job), Ok(destination.clone()));
    assert_eq!(std::fs::read(&destination).unwrap(), NEW);
    assert_eq!(mode(&destination), 0o600, "replacing a 0644 PDF");

    let fresh = folder.join("Fresh.pdf");
    let job = staged_job(print(&jobs, request(&fresh, false), writes(NEW)));
    assert_eq!(jobs.publish("main", job), Ok(fresh.clone()));
    assert_eq!(mode(&fresh), 0o600, "a new PDF");
    assert_eq!(names(&folder), ["Fresh.pdf", "Roadmap.pdf"]);
    std::fs::remove_dir_all(&folder).unwrap();
}
