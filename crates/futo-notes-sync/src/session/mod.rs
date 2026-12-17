use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::Mutex;

pub(crate) mod connect;
mod cycle;
mod live;

use futo_notes_core::journal::Journal;

use crate::checkpoint::{self, ConnectedState};
use crate::journal::{SyncRunJournal, SyncTrigger};
use crate::server::{HttpClients, HttpError};
use crate::sync::{ConnectInfo, PreWrite, Progress, RootGuard, SyncErrorKind, SyncSummary};

use live::LiveTask;

pub trait SyncSessionListener: Send + Sync {
    fn on_synced(&self, summary: SyncSummary);
    fn on_connected(&self);
    fn on_error(&self, message: String);
    fn on_cycle_error(&self, message: String) {
        self.on_error(message);
    }
    fn on_stopped(&self);
}

pub struct ResumeCredentials {
    pub server_url: String,
    pub token: String,
    pub user_id: String,
    pub collection_id: String,
    pub password: String,
}

/// What a hosted setup hands over once its vault is unlocked. The vault key is
/// here in place of a password, which is the whole difference between the two
/// unlock models: password mode derives the key at every connect, hosted mode
/// holds it (ADR 0003, decision 4).
pub struct HostedCredentials {
    pub server_url: String,
    pub token: String,
    pub user_id: String,
    pub collection_id: String,
    pub vault_key: [u8; 32],
    /// The device's secret store, when the server keeps blobs in a region
    /// (`blob_storage: "regional"` in its capability document). The sync
    /// engine spends the storage refresh token held there; `None` is a server
    /// that serves blobs itself.
    pub regional_storage: Option<Arc<dyn crate::VaultSecrets>>,
}

/// The running live task, if any, and how many stops this session has seen.
/// A start installs its task only if no stop arrived after it was asked for.
#[derive(Default)]
struct LiveSlot {
    task: Option<LiveTask>,
    stops: u64,
    /// Tasks a graceful stop took that may still be finishing their cycle.
    /// Every later graceful stop waits for them too: a task taken from the
    /// slot can still enter a cycle before it reads its cancel (#463).
    draining: Vec<tokio::sync::watch::Receiver<bool>>,
}

pub struct SyncSession {
    state: Arc<Mutex<Option<ConnectedState>>>,
    cycle_gate: Arc<Mutex<()>>,
    live: Arc<std::sync::Mutex<LiveSlot>>,
    journal: std::sync::Mutex<Journal>,
    /// The shell's veto over the vault folder (see [`RootGuard`]), asked before
    /// every cycle, connect and disconnect. None: nothing is vetoed.
    root_guard: std::sync::Mutex<Option<Arc<RootGuard>>>,
    clients: Result<HttpClients, HttpError>,
    /// Whether the connected token came from [`SyncSession::connect_hosted`]
    /// (a hosted sign-in or a paired agent) rather than a password login. It
    /// decides what a refused token means: a password session signs in again
    /// with the stored password; a hosted one cannot, so only the person can.
    hosted_login: std::sync::atomic::AtomicBool,
}

impl Default for SyncSession {
    fn default() -> Self {
        Self {
            state: Arc::default(),
            cycle_gate: Arc::default(),
            live: Arc::default(),
            journal: std::sync::Mutex::default(),
            root_guard: std::sync::Mutex::default(),
            clients: HttpClients::new(),
            hosted_login: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl SyncSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn clients(&self) -> Result<&HttpClients, SyncErrorKind> {
        self.clients
            .as_ref()
            .map_err(|error| connect::http_error(error.clone()))
    }

    /// Points this session's runs at an instance journal. Sessions start with a
    /// disabled one, so a shell that has not resolved a data directory — every
    /// native shell today — journals nothing and behaves exactly as before.
    pub fn set_journal(&self, journal: Journal) {
        if let Ok(mut current) = self.journal.lock() {
            *current = journal;
        }
    }

    /// Has every later cycle, connect and disconnect ask `guard` about the vault
    /// folder first. A refused cycle ends with [`SyncErrorKind::FolderRefused`]
    /// having read and written nothing, and live sync stops on it. A development
    /// build installs one that applies the folder-owner rule, so a folder a
    /// production install came to own after the session started is never synced.
    pub fn set_root_guard(&self, guard: Arc<RootGuard>) {
        if let Ok(mut current) = self.root_guard.lock() {
            *current = Some(guard);
        }
    }

    fn root_guard_handle(&self) -> Option<Arc<RootGuard>> {
        self.root_guard.lock().ok().and_then(|guard| guard.clone())
    }

    async fn check_root(&self, root: &Path) -> Result<(), SyncErrorKind> {
        cycle::check_root(self.root_guard_handle().as_ref(), root).await
    }

    fn journal_handle(&self) -> Journal {
        self.journal
            .lock()
            .map(|journal| journal.clone())
            .unwrap_or_default()
    }

    pub async fn connect(
        &self,
        root: &Path,
        server: &str,
        password: &str,
    ) -> Result<ConnectInfo, SyncErrorKind> {
        self.stop_live();
        let _gate = self.cycle_gate.lock().await;
        self.check_root(root).await?;
        let (state, info) = connect::connect(self.clients()?, root, server, password).await?;
        self.install(state, false).await;
        Ok(info)
    }

    /// Connects with secrets a hosted setup already holds, rather than with a
    /// password. This is what makes the end of the hosted wizard a session that
    /// can run a cycle; [`crate::HostedSetup::connect_sync`] is the only caller,
    /// because it is the thing that knows the key and the token are real.
    pub async fn connect_hosted(
        &self,
        root: &Path,
        credentials: HostedCredentials,
    ) -> Result<(), SyncErrorKind> {
        self.stop_live();
        let _gate = self.cycle_gate.lock().await;
        self.check_root(root).await?;
        let state = connect::hosted(self.clients()?, root, credentials)?;
        self.install(state, true).await;
        Ok(())
    }

    pub async fn resume(
        &self,
        root: &Path,
        credentials: ResumeCredentials,
    ) -> Result<(), SyncErrorKind> {
        self.stop_live();
        let _gate = self.cycle_gate.lock().await;
        self.check_root(root).await?;
        let state = connect::resume(
            self.clients()?,
            root,
            &credentials.server_url,
            &credentials.token,
            &credentials.user_id,
            &credentials.collection_id,
            &credentials.password,
        )
        .await?;
        self.install(state, false).await;
        Ok(())
    }

    async fn install(&self, state: ConnectedState, hosted_login: bool) {
        let mut current = self.state.lock().await;
        self.hosted_login
            .store(hosted_login, std::sync::atomic::Ordering::Release);
        *current = Some(state);
    }

    /// Whether this session signed in with hosted credentials (see the
    /// field). Read with the state it describes.
    pub(crate) fn hosted_login(&self) -> bool {
        self.hosted_login.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Marks a test session as a password login without a password server.
    #[cfg(test)]
    pub(crate) fn as_password_login(self) -> Self {
        self.hosted_login
            .store(false, std::sync::atomic::Ordering::Release);
        self
    }

    pub async fn sync(
        &self,
        root: &Path,
        progress: &Progress,
        pre_write: &PreWrite,
    ) -> Result<SyncSummary, SyncErrorKind> {
        cycle::run(
            &self.state,
            &self.cycle_gate,
            root,
            progress,
            pre_write,
            &SyncRunJournal::new(self.journal_handle(), SyncTrigger::Manual),
            self.clients()?,
            self.root_guard_handle().as_ref(),
        )
        .await
    }

    pub async fn snapshot(&self) -> Option<ConnectedState> {
        self.state.lock().await.clone()
    }

    pub fn status(&self) -> Option<ConnectedState> {
        self.state.try_lock().ok().and_then(|state| state.clone())
    }

    pub async fn is_connected(&self) -> bool {
        self.state.lock().await.is_some()
    }

    pub async fn disconnect(&self, root: &Path) -> Result<(), SyncErrorKind> {
        self.stop_live();
        let _gate = self.cycle_gate.lock().await;
        // A disconnected device must not leave its bearer token usable on the
        // server. Network failure cannot keep the local vault connected, so
        // revocation is best-effort and bounded by the HTTP client's timeout.
        let connected = self.state.lock().await.clone();
        if let Some(state) = connected {
            if let Ok(http) = self.clients().and_then(|clients| {
                clients
                    .for_base(&state.base_url)
                    .map_err(connect::http_error)
            }) {
                let _ = http.token(&state.token).logout().await;
            }
        }
        *self.state.lock().await = None;
        // The session is gone either way; a folder the guard refuses is not
        // written to, not even to demote its checkpoint.
        self.check_root(root).await?;
        checkpoint::demote(root).map_err(SyncErrorKind::Io)
    }

    /// Starts the live task. The request is taken when this is called, not
    /// when the returned future runs: a `stop_live` or `stop_live_and_wait`
    /// called in between voids it, and it then resolves `Ok` without starting
    /// anything. A shell that hands the future to another task (the FFI runs
    /// it on the runtime) can therefore stop live sync at any point after
    /// asking for it, and the stop wins (#278).
    pub fn start_live(
        &self,
        root: PathBuf,
        listener: Arc<dyn SyncSessionListener>,
        pre_write: Arc<PreWrite>,
    ) -> impl Future<Output = Result<(), SyncErrorKind>> + Send + 'static {
        let asked_after = self.live.lock().map(|live| live.stops).ok();
        let live = Arc::clone(&self.live);
        let state = Arc::clone(&self.state);
        let cycle_gate = Arc::clone(&self.cycle_gate);
        let journal = self.journal_handle();
        let root_guard = self.root_guard_handle();
        let clients = self.clients().cloned();
        async move {
            if state.lock().await.is_none() {
                return Err(SyncErrorKind::NotConnected);
            }
            let clients = clients?;
            let mut live = live.lock().map_err(|_| live_lock_poisoned())?;
            if Some(live.stops) != asked_after {
                return Ok(());
            }
            if let Some(task) = live.task.take() {
                task.abort();
            }
            live.task = Some(live::spawn_live_task(
                state, cycle_gate, root, listener, pre_write, journal, clients, root_guard,
            ));
            Ok(())
        }
    }

    pub fn note_changed(&self) {
        if let Ok(live) = self.live.lock() {
            if let Some(task) = live.task.as_ref() {
                task.notify_note_changed();
            }
        }
    }

    pub fn stop_live(&self) {
        if let Some(task) = self.end_live() {
            task.abort();
        }
    }

    /// Stop the live task and wait until any cycle already holding the vault is done.
    /// Like `stop_live`, the stop takes effect when this is called. It also
    /// waits for every task an earlier graceful stop took and is still
    /// finishing, so whichever stop returns, no live task is left running.
    pub fn stop_live_and_wait(&self) -> impl Future<Output = ()> + Send + 'static {
        let (live_task, draining) = match self.live.lock() {
            Ok(mut live) => {
                live.stops = live.stops.wrapping_add(1);
                live.draining.retain(live::still_running);
                let task = live.task.take();
                if let Some(task) = task.as_ref() {
                    task.request_stop();
                    live.draining.push(task.finished());
                }
                (task, live.draining.clone())
            }
            Err(_) => (None, Vec::new()),
        };
        let cycle_gate = Arc::clone(&self.cycle_gate);
        async move {
            if let Some(task) = live_task {
                task.stop_and_wait().await;
            }
            for finished in draining {
                live::wait_finished(finished).await;
            }
            let _gate = cycle_gate.lock().await;
        }
    }

    /// Takes the live task and voids every start asked for before now.
    fn end_live(&self) -> Option<LiveTask> {
        let mut live = self.live.lock().ok()?;
        live.stops = live.stops.wrapping_add(1);
        live.task.take()
    }
}

fn live_lock_poisoned() -> SyncErrorKind {
    SyncErrorKind::Io("live task lock poisoned".into())
}

#[cfg(test)]
mod disconnect_tests;
#[cfg(test)]
mod root_guard_tests;

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn connected() -> ConnectedState {
        ConnectedState {
            base_url: "http://127.0.0.1:1".into(),
            token: "token".into(),
            user_id: "user".into(),
            collection_id: "collection".into(),
            vault_key: [3; 32],
            object_map: HashMap::new(),
            pending_creates: HashMap::new(),
            max_version: 0,
            pull_cursor: 0,
            oversize_skip: HashMap::new(),
            storage: None,
            checkpoint: Default::default(),
            folders: crate::checkpoint::FolderState::adopted_for_tests(),
        }
    }

    #[tokio::test]
    async fn status_is_nonblocking_and_reports_lock_contention_as_unavailable() {
        let session = SyncSession::new();
        *session.state.lock().await = Some(connected());
        assert_eq!(session.status().unwrap().collection_id, "collection");

        let _held = session.state.lock().await;
        assert!(session.status().is_none());
    }

    struct SilentListener;

    impl SyncSessionListener for SilentListener {
        fn on_synced(&self, _summary: SyncSummary) {}
        fn on_connected(&self) {}
        fn on_error(&self, _message: String) {}
        fn on_stopped(&self) {}
    }

    fn start_args() -> (PathBuf, Arc<dyn SyncSessionListener>, Arc<PreWrite>) {
        (
            std::env::temp_dir().join("sync-live-never-written"),
            Arc::new(SilentListener),
            Arc::new(|_: &str| {}),
        )
    }

    fn is_live(session: &SyncSession) -> bool {
        session.live.lock().unwrap().task.is_some()
    }

    /// #278: a shell that backgrounds the app between asking for live sync and
    /// that request being carried out must not get live sync anyway.
    #[tokio::test]
    async fn stop_live_voids_a_start_live_that_has_not_run_yet() {
        let session = SyncSession::new();
        *session.state.lock().await = Some(connected());
        let (root, listener, pre_write) = start_args();

        let start = session.start_live(root, listener, pre_write);
        session.stop_live();
        start.await.unwrap();

        assert!(!is_live(&session));
    }

    #[tokio::test]
    async fn stop_live_and_wait_voids_a_start_live_that_has_not_run_yet() {
        let session = SyncSession::new();
        *session.state.lock().await = Some(connected());
        let (root, listener, pre_write) = start_args();

        let start = session.start_live(root, listener, pre_write);
        session.stop_live_and_wait().await;
        start.await.unwrap();

        assert!(!is_live(&session));
    }

    /// The same race inside the body: the connected check awaits the state
    /// lock, and a stop can land while it is parked there.
    #[tokio::test]
    async fn stop_live_voids_a_start_live_parked_on_the_connected_check() {
        let session = Arc::new(SyncSession::new());
        *session.state.lock().await = Some(connected());
        let held = session.state.lock().await;
        let start = {
            let session = Arc::clone(&session);
            tokio::spawn(async move {
                let (root, listener, pre_write) = start_args();
                session.start_live(root, listener, pre_write).await
            })
        };

        tokio::task::yield_now().await;
        assert!(!start.is_finished());
        session.stop_live();
        drop(held);
        start.await.unwrap().unwrap();

        assert!(!is_live(&session));
    }

    /// A stop only voids starts asked for before it: a later start still runs.
    #[tokio::test]
    async fn start_live_after_stop_live_still_starts() {
        let session = SyncSession::new();
        *session.state.lock().await = Some(connected());
        session.stop_live();
        let (root, listener, pre_write) = start_args();

        session.start_live(root, listener, pre_write).await.unwrap();

        assert!(is_live(&session));
        session.stop_live();
    }

    #[tokio::test]
    async fn stop_live_and_wait_observes_the_cycle_gate() {
        let session = Arc::new(SyncSession::new());
        let held = session.cycle_gate.lock().await;
        let waiting = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.stop_live_and_wait().await })
        };

        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        drop(held);
        waiting.await.unwrap();
    }

    /// #463: a second graceful stop, asked for while the first is still
    /// draining the task it took, must not return before that task ends:
    /// the slot is already empty, and the cycle gate alone is free in the
    /// moment before the old task enters another cycle.
    #[tokio::test]
    async fn a_second_graceful_stop_waits_for_the_task_the_first_one_took() {
        let session = SyncSession::new();
        let (release, released) = tokio::sync::oneshot::channel::<()>();
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed = Arc::clone(&ended);
        session.live.lock().unwrap().task = Some(live::spawn_for_test(|mut cancel| async move {
            cancel.recv().await;
            let _ = released.await;
            observed.store(true, std::sync::atomic::Ordering::SeqCst);
        }));

        let first = tokio::spawn(session.stop_live_and_wait());
        tokio::task::yield_now().await;
        let second = session.stop_live_and_wait();
        tokio::pin!(second);
        let early = tokio::time::timeout(std::time::Duration::from_millis(50), &mut second).await;
        assert!(
            early.is_err(),
            "the second stop returned while the first one's task ran"
        );

        release.send(()).unwrap();
        second.await;
        assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
        first.await.unwrap();
    }

    /// A stop takes effect when it is called, not when its future is first
    /// polled: a second stop awaited before the first one's future runs
    /// still ends the task instead of waiting on it forever.
    #[tokio::test]
    async fn a_stop_not_yet_awaited_does_not_block_a_later_one() {
        let session = SyncSession::new();
        session.live.lock().unwrap().task = Some(live::spawn_for_test(|mut cancel| async move {
            cancel.recv().await;
        }));

        let first = session.stop_live_and_wait();
        let second = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            session.stop_live_and_wait(),
        )
        .await;
        assert!(
            second.is_ok(),
            "the second stop waited on a task nobody had told to stop"
        );
        first.await;
    }
}
