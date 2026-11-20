//! One export's private file, from the print to where the person asked for it. The engine
//! prints into a hidden file this export made, beside the destination (so the last step is a
//! rename on one filesystem); it is checked and post-processed there; and only when the page
//! says the note it printed is still the one it shows does `publish` move it onto the
//! destination in one step. Every other ending (a failed or blank print, unreadable output, a
//! note change, a timeout, an engine that answers after the timeout) removes only that hidden
//! file: an export never destroys or partly writes over a file already there.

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
    staged: HashMap<u64, Staged>,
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
    /// The person confirmed replacing a file there (the save dialog). Otherwise a file already
    /// there is never replaced.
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
    let invalid = || PdfExportError::new(Reason::InvalidPath, Some(path.replace('\0', "\\0")));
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
        let (job, reservation) = self.reserve(&request.window)?;
        if !request.replace && request.destination.symlink_metadata().is_ok() {
            return Err(PdfExportError::new(Reason::Exists, None));
        }
        let file = create_private_file(&request.destination, job)?;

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
                        file: file.clone(),
                        _reservation: reservation,
                    };
                    drop(waiting);
                    remove(&file);
                    abandon(job);
                    return Err(PdfExportError::new(Reason::Timeout, None));
                }
                drop(waiting);
                receiver.try_recv().unwrap_or_else(|_| Err(no_answer()))
            }
        };

        let result = answer
            .and_then(|()| check_pdf(&file))
            .and_then(|()| inspect(&file));
        let printed = match result {
            Ok(Inspected::Drawn) => {
                self.lock().staged.insert(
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
        drop(reservation);
        printed
    }

    /// Moves `job`'s file onto its destination in one step: replacing a file there when the
    /// person confirmed it, otherwise only where none is. Answers the destination.
    pub(super) fn publish(&self, window: &str, job: u64) -> Result<PathBuf, PdfExportError> {
        let staged = self.take(window, job).ok_or_else(|| {
            PdfExportError::new(
                Reason::WriteFailed,
                Some(format!("export {job} is not waiting to be saved")),
            )
        })?;
        let installed = if staged.replace {
            std::fs::rename(&staged.file, &staged.destination)
                .map(|()| true)
                .map_err(|error| error.to_string())
        } else {
            futo_notes_core::files::move_no_replace(&staged.file, &staged.destination)
        };
        match installed {
            Ok(true) => Ok(staged.destination),
            Ok(false) => {
                remove(&staged.file);
                Err(PdfExportError::new(Reason::Exists, None))
            }
            Err(detail) => {
                remove(&staged.file);
                Err(PdfExportError::new(Reason::WriteFailed, Some(detail)))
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

    /// This window's turn to print. Files it printed and never published or discarded (a page
    /// reloaded mid-export) are removed: the page runs one export at a time.
    fn reserve(&self, window: &str) -> Result<(u64, Reservation), PdfExportError> {
        let mut jobs = self.lock();
        if jobs.printing.contains(window) {
            return Err(PdfExportError::new(Reason::Busy, None));
        }
        let orphans: Vec<u64> = jobs
            .staged
            .iter()
            .filter(|(_, staged)| staged.window == window)
            .map(|(&job, _)| job)
            .collect();
        for job in orphans {
            if let Some(staged) = jobs.staged.remove(&job) {
                remove(&staged.file);
            }
        }
        jobs.printing.insert(window.to_owned());
        jobs.next += 1;
        let job = jobs.next;
        Ok((
            job,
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
        file: PathBuf,
        _reservation: Reservation,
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
            Slot::Abandoned { file, _reservation } => {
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
    PdfExportError::new(
        Reason::PrintFailed,
        Some("the print job ended without an answer".into()),
    )
}

/// A new hidden file beside `destination`, made by this export (never one already there).
fn create_private_file(destination: &Path, job: u64) -> Result<PathBuf, PdfExportError> {
    let parent = destination.parent().unwrap_or(Path::new("."));
    for attempt in 0..16 {
        let file = parent.join(format!(
            ".futo-notes-export-{}-{job}-{attempt}.pdf",
            std::process::id()
        ));
        match OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(_) => return Ok(file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(PdfExportError::new(
                    Reason::WriteFailed,
                    Some(format!("{error} ({})", parent.display())),
                ))
            }
        }
    }
    Err(PdfExportError::new(
        Reason::WriteFailed,
        Some(format!("no free name in {}", parent.display())),
    ))
}

/// The engine wrote a PDF: something, starting with the PDF header.
fn check_pdf(file: &Path) -> Result<(), PdfExportError> {
    let invalid = |detail: String| PdfExportError::new(Reason::InvalidOutput, Some(detail));
    let mut head = [0u8; 5];
    let mut opened = std::fs::File::open(file).map_err(|error| invalid(error.to_string()))?;
    match opened.read_exact(&mut head) {
        Ok(()) if &head == b"%PDF-" => Ok(()),
        Ok(()) => Err(invalid("not a PDF".into())),
        Err(_) => Err(invalid("the print wrote nothing".into())),
    }
}

fn remove(file: &Path) {
    match std::fs::remove_file(file) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            futo_notes_core::log_to_stderr!(
                "[pdf-export] could not remove {}: {error}",
                file.display()
            );
        }
    }
}

#[cfg(test)]
mod tests;
