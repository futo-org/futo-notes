//! One export's private file, from the print to where the person asked for it. The engine
//! prints into a file this export made inside a hidden folder of its own, beside the
//! destination (so the last step is a rename on one filesystem); it is checked and
//! post-processed there; and only when the page says the note it printed is still the one it
//! shows does `publish` move it onto the destination in one step. Every other ending (a failed
//! or blank print, unreadable output, a note change, a timeout, an engine that answers after
//! the timeout) removes only that file and its folder: an export never destroys or partly
//! writes over a file already there.
//!
//! The note is the person's own: on Unix the folder is owner-only (0700) and the file in it
//! too (0600), so no other user reads a print however the engine or the link pass rewrites the
//! file, and the PDF it publishes is owner-only (0600) whatever the file it replaces allowed.
//! On Windows both inherit the destination folder's access rules, as any file saved there.

use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::{PdfExportError, Reason};

/// Called once, from any thread, when the engine has printed into the job's file (`Ok`) or
/// failed. Dropped uncalled, it answers a failure itself.
pub(crate) type Done = Box<dyn FnOnce(Result<(), PdfExportError>) + Send + 'static>;

/// The exports of every window: which are printing, and which are printed and waiting for the
/// page to publish or discard them.
#[derive(Default, Clone)]
pub(crate) struct PdfJobs {
    shared: Arc<Mutex<Jobs>>,
}

#[derive(Default)]
struct Jobs {
    next: u64,
    /// Windows whose print is running, one that timed out included until its engine answers:
    /// one export per window.
    printing: HashSet<String>,
    /// How many times each window's page has started loading: a print begun under an earlier
    /// page has nobody left to publish or discard it.
    pages: HashMap<String, u64>,
    /// The app is exiting: nothing more is staged.
    closed: bool,
    /// Private files of prints that have not ended (a timed-out one until its engine answers).
    unfinished: HashMap<u64, PathBuf>,
    staged: HashMap<u64, Staged>,
}

impl Jobs {
    fn page(&self, window: &str) -> u64 {
        self.pages.get(window).copied().unwrap_or(0)
    }

    /// Removes every file `window` printed and has not published or discarded.
    fn discard_staged_of(&mut self, window: &str) {
        self.staged.retain(|_, staged| {
            let keep = staged.window != window;
            if !keep {
                remove(&staged.file);
            }
            keep
        });
    }
}

struct Staged {
    window: String,
    file: PathBuf,
    destination: PathBuf,
    replace: bool,
}

pub(super) struct Request {
    pub window: String,
    pub destination: PathBuf,
    /// The person confirmed replacing the file that was there when they chose the destination
    /// (the save dialog). Otherwise a file there is never replaced, one made since included.
    pub replace: bool,
    pub timeout: Duration,
}

/// What the platform's look at a printed file found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Inspected {
    Drawn,
    /// Nothing drawn on any page: the page can get ready and print again.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Blank,
}

/// How a print ended that did not fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Printed {
    /// Printed and checked, waiting for `publish_note_pdf` or `discard_note_pdf`.
    Staged { job: u64 },
    /// Blank (Linux); nothing is left on disk.
    Blank,
}

/// The absolute path a PDF may be written at: checked before anything reaches the engine,
/// whose own path conversions abort on an embedded NUL.
pub(super) fn destination(path: &str) -> Result<PathBuf, PdfExportError> {
    let invalid = || PdfExportError::noted(Reason::InvalidPath, path.replace('\0', "\\0"));
    if path.contains('\0') {
        return Err(invalid());
    }
    let destination = PathBuf::from(path);
    if !destination.is_absolute() || destination.file_name().is_none() {
        return Err(invalid());
    }
    match destination.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Ok(destination),
        _ => Err(invalid()),
    }
}

impl PdfJobs {
    fn lock(&self) -> MutexGuard<'_, Jobs> {
        lock(&self.shared)
    }

    /// Prints into a new private file through `dispatch` (handed the file, the job id and the
    /// completion), waits up to the request's timeout, checks the file is a PDF and lets
    /// `inspect` look at it (and post-process it in place). `abandon` runs once if the engine
    /// does not answer in time; the file is removed then and again when the engine answers.
    pub(super) fn print(
        &self,
        request: Request,
        dispatch: impl FnOnce(PathBuf, u64, Done),
        abandon: impl FnOnce(u64),
        inspect: impl FnOnce(&Path) -> Result<Inspected, PdfExportError>,
    ) -> Result<Printed, PdfExportError> {
        let (job, page, reservation) = self.reserve(&request.window)?;
        if !request.replace && request.destination.symlink_metadata().is_ok() {
            return Err(PdfExportError::new(Reason::Exists));
        }
        let file = create_private_file(&request.destination, job)?;
        self.lock().unfinished.insert(job, file.clone());

        let (sender, receiver) = mpsc::channel();
        let slot = Arc::new(Mutex::new(Slot::Waiting(sender)));
        let completer = Completer {
            slot: Arc::clone(&slot),
            answered: false,
        };
        dispatch(
            file.clone(),
            job,
            Box::new(move |result| completer.complete(result)),
        );

        let answer = match receiver.recv_timeout(request.timeout) {
            Ok(answer) => answer,
            Err(_) => {
                let mut waiting = lock(&slot);
                if matches!(*waiting, Slot::Waiting(_)) {
                    // The engine may still write: its answer removes the file again and only
                    // then lets this window print again.
                    *waiting = Slot::Abandoned {
                        job,
                        file: file.clone(),
                        reservation,
                    };
                    drop(waiting);
                    remove(&file);
                    abandon(job);
                    return Err(PdfExportError::new(Reason::Timeout));
                }
                drop(waiting);
                receiver.try_recv().unwrap_or_else(|_| Err(no_answer()))
            }
        };

        let result = answer
            .and_then(|()| check_pdf(&file))
            .and_then(|()| inspect(&file));
        let mut jobs = self.lock();
        jobs.unfinished.remove(&job);
        let printed = match result {
            Ok(Inspected::Drawn) if jobs.closed || jobs.page(&request.window) != page => {
                remove(&file);
                Err(PdfExportError::noted(
                    Reason::PrintFailed,
                    "the page that asked for the print is gone",
                ))
            }
            Ok(Inspected::Drawn) => {
                jobs.staged.insert(
                    job,
                    Staged {
                        window: request.window,
                        file,
                        destination: request.destination,
                        replace: request.replace,
                    },
                );
                Ok(Printed::Staged { job })
            }
            Ok(Inspected::Blank) => {
                remove(&file);
                Ok(Printed::Blank)
            }
            Err(error) => {
                remove(&file);
                Err(error)
            }
        };
        drop(jobs);
        drop(reservation);
        printed
    }

    /// `window`'s page started loading: the page that could publish or discard its prints is
    /// gone. Their files are removed, and a print still running removes its own when it ends.
    pub(crate) fn page_loaded(&self, window: &str) {
        let mut jobs = self.lock();
        *jobs.pages.entry(window.to_owned()).or_default() += 1;
        jobs.discard_staged_of(window);
    }

    /// The app is exiting: every private file goes, printed or still printing.
    pub(crate) fn discard_all(&self) {
        let mut jobs = self.lock();
        jobs.closed = true;
        for (_, staged) in jobs.staged.drain() {
            remove(&staged.file);
        }
        for (_, file) in jobs.unfinished.drain() {
            remove(&file);
        }
    }

    /// Moves `job`'s file onto its destination in one step: replacing a file there when the
    /// person confirmed it, otherwise only where none is. Answers the destination.
    pub(super) fn publish(&self, window: &str, job: u64) -> Result<PathBuf, PdfExportError> {
        let staged = self.take(window, job).ok_or_else(|| {
            PdfExportError::noted(
                Reason::WriteFailed,
                format!("export {job} is not waiting to be saved"),
            )
        })?;
        if let Err(error) = owner_only(&staged.file) {
            remove(&staged.file);
            return Err(PdfExportError::system(Reason::WriteFailed, error));
        }
        let installed = if staged.replace {
            std::fs::rename(&staged.file, &staged.destination)
                .map(|()| true)
                .map_err(|error| PdfExportError::system(Reason::WriteFailed, error))
        } else {
            // Its error is the app's account with the OS's words inside: logged.
            futo_notes_core::files::move_no_replace(&staged.file, &staged.destination)
                .map_err(|detail| PdfExportError::noted(Reason::WriteFailed, detail))
        };
        match installed {
            Ok(true) => {
                remove(&staged.file);
                // A filesystem with no link or rename to install by copies the bytes into a
                // new file, made with the default mode.
                if let Err(error) = owner_only(&staged.destination) {
                    futo_notes_core::log_to_stderr!(
                        "[pdf-export] could not make {} owner-only: {error}",
                        staged.destination.display()
                    );
                }
                Ok(staged.destination)
            }
            Ok(false) => {
                remove(&staged.file);
                Err(PdfExportError::new(Reason::Exists))
            }
            Err(error) => {
                remove(&staged.file);
                Err(error)
            }
        }
    }

    /// Removes `job`'s file; its destination is never touched.
    pub(super) fn discard(&self, window: &str, job: u64) {
        if let Some(staged) = self.take(window, job) {
            remove(&staged.file);
        }
    }

    fn take(&self, window: &str, job: u64) -> Option<Staged> {
        let mut jobs = self.lock();
        if jobs.staged.get(&job)?.window != window {
            return None;
        }
        jobs.staged.remove(&job)
    }

    /// This window's turn to print, with the page it prints for. Files it printed and never
    /// published or discarded are removed: the page runs one export at a time.
    fn reserve(&self, window: &str) -> Result<(u64, u64, Reservation), PdfExportError> {
        let mut jobs = self.lock();
        if jobs.printing.contains(window) {
            return Err(PdfExportError::new(Reason::Busy));
        }
        jobs.discard_staged_of(window);
        jobs.printing.insert(window.to_owned());
        jobs.next += 1;
        let job = jobs.next;
        Ok((
            job,
            jobs.page(window),
            Reservation {
                shared: Arc::clone(&self.shared),
                window: window.to_owned(),
            },
        ))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A window's print in progress; dropped, the window may print again.
struct Reservation {
    shared: Arc<Mutex<Jobs>>,
    window: String,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        lock(&self.shared).printing.remove(&self.window);
    }
}

enum Slot {
    Waiting(mpsc::Sender<Result<(), PdfExportError>>),
    /// The export gave up waiting: the engine's answer removes the file and frees the window.
    Abandoned {
        job: u64,
        file: PathBuf,
        reservation: Reservation,
    },
    Answered,
}

struct Completer {
    slot: Arc<Mutex<Slot>>,
    answered: bool,
}

impl Completer {
    fn complete(mut self, result: Result<(), PdfExportError>) {
        self.answer(result);
    }

    fn answer(&mut self, result: Result<(), PdfExportError>) {
        self.answered = true;
        let previous = std::mem::replace(&mut *lock(&self.slot), Slot::Answered);
        match previous {
            Slot::Waiting(sender) => {
                let _ = sender.send(result);
            }
            Slot::Abandoned {
                job,
                file,
                reservation,
            } => {
                lock(&reservation.shared).unfinished.remove(&job);
                remove(&file);
                futo_notes_core::log_to_stderr!(
                    "[pdf-export] a print answered after the export gave up; its file was removed"
                );
            }
            Slot::Answered => {}
        }
    }
}

impl Drop for Completer {
    fn drop(&mut self) {
        if !self.answered {
            self.answer(Err(no_answer()));
        }
    }
}

fn no_answer() -> PdfExportError {
    PdfExportError::noted(Reason::PrintFailed, "the print job ended without an answer")
}

/// A new file for the engine to print into, in a new hidden owner-only folder beside
/// `destination` (never a folder or file already there).
fn create_private_file(destination: &Path, job: u64) -> Result<PathBuf, PdfExportError> {
    let parent = destination.parent().unwrap_or(Path::new("."));
    let failed = |error: std::io::Error| {
        futo_notes_core::log_to_stderr!("[pdf-export] staging in {}: {error}", parent.display());
        PdfExportError::system(Reason::WriteFailed, error)
    };
    for attempt in 0..16 {
        let folder = parent.join(format!(
            ".futo-notes-export-{}-{job}-{attempt}",
            std::process::id()
        ));
        match private_folder().create(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(failed(error)),
        }
        let file = folder.join(STAGED_NAME);
        return match private_file().open(&file) {
            Ok(_) => Ok(file),
            Err(error) => {
                remove(&file);
                Err(failed(error))
            }
        };
    }
    Err(PdfExportError::noted(
        Reason::WriteFailed,
        format!("no free name in {}", parent.display()),
    ))
}

/// The staged file's name in its folder.
const STAGED_NAME: &str = "print.pdf";

fn private_folder() -> std::fs::DirBuilder {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// `file` readable and writable by its owner only (Unix; elsewhere left to the folder's rules).
fn owner_only(file: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        Ok(())
    }
}

/// The engine wrote something starting with the PDF header (the platform look then parses it:
/// `readable.rs`).
fn check_pdf(file: &Path) -> Result<(), PdfExportError> {
    let invalid = |note: &str| PdfExportError::noted(Reason::InvalidOutput, note);
    let mut head = [0u8; 5];
    let mut opened = std::fs::File::open(file)
        .map_err(|error| PdfExportError::system(Reason::InvalidOutput, error))?;
    match opened.read_exact(&mut head) {
        Ok(()) if &head == b"%PDF-" => Ok(()),
        Ok(()) => Err(invalid("not a PDF")),
        Err(_) => Err(invalid("the print wrote nothing")),
    }
}

/// Removes a staged `file` and the hidden folder this export made for it (only once empty).
fn remove(file: &Path) {
    let gone = |result: std::io::Result<()>| match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    };
    let removed = gone(std::fs::remove_file(file)).and_then(|()| {
        file.parent()
            .map_or(Ok(()), |folder| gone(std::fs::remove_dir(folder)))
    });
    if let Err(error) = removed {
        futo_notes_core::log_to_stderr!(
            "[pdf-export] could not remove {}: {error}",
            file.display()
        );
    }
}

#[cfg(test)]
mod tests;
