mod connected_stream;
mod event_stream;
mod runner;

use std::path::PathBuf;
use std::sync::Arc;

use futo_notes_core::journal::Journal;
use tokio::sync::{mpsc, watch, Mutex};

use crate::checkpoint::ConnectedState;
use crate::server::HttpClients;
use crate::sync::{PreWrite, RootGuard};

use super::SyncSessionListener;

/// Everything the live task owns for its whole lifetime — the same set it hands
/// to a fresh `LiveCycle` after every reconnect.
pub(super) struct LiveTaskContext {
    pub(super) state: Arc<Mutex<Option<ConnectedState>>>,
    pub(super) cycle_gate: Arc<Mutex<()>>,
    pub(super) root: PathBuf,
    pub(super) listener: Arc<dyn SyncSessionListener>,
    pub(super) pre_write: Arc<PreWrite>,
    pub(super) journal: Journal,
    pub(super) clients: HttpClients,
    pub(super) root_guard: Option<Arc<RootGuard>>,
}

pub(super) struct LiveTask {
    cancel: mpsc::Sender<()>,
    note_changed: mpsc::Sender<()>,
    task: tokio::task::JoinHandle<()>,
    /// Turns true when the task returns; its sender drops, closing it, if
    /// the task is aborted instead. Outlives the handle, so a stop that comes
    /// after the one that took this task can still wait for it.
    finished: watch::Receiver<bool>,
}

impl LiveTask {
    pub(super) fn notify_note_changed(&self) {
        let _ = self.note_changed.try_send(());
    }

    pub(super) fn abort(self) {
        let _ = self.cancel.try_send(());
        self.task.abort();
    }

    pub(super) fn finished(&self) -> watch::Receiver<bool> {
        self.finished.clone()
    }

    /// Asks the task to stop after its current cycle, at once rather than
    /// when a future is polled, so a later stop never waits on a task that
    /// was never told to stop.
    pub(super) fn request_stop(&self) {
        let _ = self.cancel.try_send(());
    }

    pub(super) async fn stop_and_wait(self) {
        self.request_stop();
        let _ = self.task.await;
    }
}

pub(super) fn spawn_live_task(
    state: Arc<Mutex<Option<ConnectedState>>>,
    cycle_gate: Arc<Mutex<()>>,
    root: PathBuf,
    listener: Arc<dyn SyncSessionListener>,
    pre_write: Arc<PreWrite>,
    journal: Journal,
    clients: HttpClients,
    root_guard: Option<Arc<RootGuard>>,
) -> LiveTask {
    let (cancel_sender, cancel_receiver) = mpsc::channel(1);
    let (note_changed_sender, note_changed_receiver) = mpsc::channel(1);
    let (finished_sender, finished) = watch::channel(false);
    let task = tokio::spawn(async move {
        runner::run_live_task(
            LiveTaskContext {
                state,
                cycle_gate,
                root,
                listener,
                pre_write,
                journal,
                clients,
                root_guard,
            },
            cancel_receiver,
            note_changed_receiver,
        )
        .await;
        let _ = finished_sender.send(true);
    });

    LiveTask {
        cancel: cancel_sender,
        note_changed: note_changed_sender,
        task,
        finished,
    }
}

/// Resolves once the task behind `finished` has returned or was aborted.
pub(super) async fn wait_finished(mut finished: watch::Receiver<bool>) {
    let _ = finished.wait_for(|done| *done).await;
}

/// Still running: not returned, not aborted.
pub(super) fn still_running(finished: &watch::Receiver<bool>) -> bool {
    !*finished.borrow() && finished.has_changed().is_ok()
}

/// A task running `body` with this module's cancel channel, for tests.
#[cfg(test)]
pub(super) fn spawn_for_test<F>(body: impl FnOnce(mpsc::Receiver<()>) -> F) -> LiveTask
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let (cancel, receive_cancel) = mpsc::channel(1);
    let (note_changed, _) = mpsc::channel(1);
    let (finished_sender, finished) = watch::channel(false);
    let body = body(receive_cancel);
    let task = tokio::spawn(async move {
        body.await;
        let _ = finished_sender.send(true);
    });
    LiveTask {
        cancel,
        note_changed,
        task,
        finished,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[tokio::test]
    async fn graceful_stop_waits_for_task_cleanup_instead_of_aborting_it() {
        let cleaned_up = Arc::new(AtomicBool::new(false));
        let observed_cleanup = Arc::clone(&cleaned_up);
        spawn_for_test(|mut receive_cancel| async move {
            receive_cancel.recv().await;
            tokio::task::yield_now().await;
            observed_cleanup.store(true, Ordering::Relaxed);
        })
        .stop_and_wait()
        .await;

        assert!(cleaned_up.load(Ordering::Relaxed));
    }
}
