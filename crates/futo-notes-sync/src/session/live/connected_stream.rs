use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futo_notes_core::journal::Journal;
use tokio::sync::{mpsc, Mutex};
use tokio::time::{interval, Instant, MissedTickBehavior};

use crate::checkpoint::ConnectedState;
use crate::journal::{SyncRunJournal, SyncTrigger};
use crate::server::HttpClients;
use crate::sync::{PreWrite, RootGuard, SyncErrorKind};

use super::super::{cycle, SyncSessionListener};
use super::event_stream::EventStream;

pub(super) const SAFETY_POLL: Duration = Duration::from_secs(45);
const READ_IDLE: Duration = Duration::from_secs(90);
const REMOTE_CHANGE_DEBOUNCE: Duration = Duration::from_millis(300);
const LOCAL_CHANGE_DEBOUNCE: Duration = Duration::from_secs(1);

pub(super) struct LiveSchedule {
    pub(super) safety_poll: tokio::time::Interval,
    local_push_at: Option<Instant>,
}

impl LiveSchedule {
    pub(super) async fn start() -> Self {
        let mut safety_poll = interval(SAFETY_POLL);
        safety_poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        safety_poll.tick().await;
        Self {
            safety_poll,
            local_push_at: None,
        }
    }
}

pub(super) struct LiveCycle<'a> {
    state: &'a Arc<Mutex<Option<ConnectedState>>>,
    cycle_gate: &'a Arc<Mutex<()>>,
    root: &'a Path,
    listener: &'a dyn SyncSessionListener,
    pre_write: &'a PreWrite,
    journal: &'a Journal,
    clients: &'a HttpClients,
    root_guard: Option<&'a Arc<RootGuard>>,
}

impl<'a> LiveCycle<'a> {
    pub(super) fn new(
        state: &'a Arc<Mutex<Option<ConnectedState>>>,
        cycle_gate: &'a Arc<Mutex<()>>,
        root: &'a Path,
        listener: &'a dyn SyncSessionListener,
        pre_write: &'a PreWrite,
        journal: &'a Journal,
        clients: &'a HttpClients,
    ) -> Self {
        Self {
            state,
            cycle_gate,
            root,
            listener,
            pre_write,
            journal,
            clients,
            root_guard: None,
        }
    }

    /// Has every cycle ask `root_guard` about the root first (see
    /// [`crate::RootGuard`]).
    pub(super) fn guarded_by(mut self, root_guard: Option<&'a Arc<RootGuard>>) -> Self {
        self.root_guard = root_guard;
        self
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum CycleOutcome {
    Continue,
    Stop,
}

pub(super) enum StreamOutcome {
    Reconnect,
    Stop,
}

pub(super) async fn run_connected_stream(
    mut response: reqwest::Response,
    generation: u64,
    live_cycle: &LiveCycle<'_>,
    cancel: &mut mpsc::Receiver<()>,
    note_changed: &mut mpsc::Receiver<()>,
    schedule: &mut LiveSchedule,
) -> StreamOutcome {
    if let Some(outcome) = run_stream_cycle(live_cycle, SyncTrigger::LiveCatchUp, generation).await
    {
        return outcome;
    }

    let mut event_stream = EventStream::default();
    let mut remote_pull_at = None;
    let mut read_idle_at = Instant::now() + READ_IDLE;

    loop {
        let remote_pull_timer = wait_until_scheduled(remote_pull_at);
        let local_push_timer = wait_until_scheduled(schedule.local_push_at);

        tokio::select! {
            // A stop wins over a timer that came due during the last cycle.
            biased;
            _ = cancel.recv() => return StreamOutcome::Stop,
            Some(()) = note_changed.recv() => {
                schedule.local_push_at = Some(Instant::now() + LOCAL_CHANGE_DEBOUNCE);
            }
            _ = local_push_timer => {
                schedule.local_push_at = None;
                if let Some(outcome) = run_stream_cycle(live_cycle, SyncTrigger::LocalChange, generation).await {
                    return outcome;
                }
            }
            _ = remote_pull_timer => {
                remote_pull_at = None;
                if let Some(outcome) = run_stream_cycle(live_cycle, SyncTrigger::RemoteChange, generation).await {
                    return outcome;
                }
            }
            _ = schedule.safety_poll.tick() => {
                if let Some(outcome) = run_stream_cycle(live_cycle, SyncTrigger::SafetyPoll, generation).await {
                    return outcome;
                }
            }
            events = read_stream_events(&mut response, &mut event_stream, read_idle_at) => {
                match events {
                    Ok(events) => {
                        read_idle_at = Instant::now() + READ_IDLE;
                        schedule_remote_pull(&events, &mut remote_pull_at);
                    }
                    Err(message) => {
                        live_cycle.listener.on_error(message);
                        return StreamOutcome::Reconnect;
                    }
                }
            }
        }
    }
}

async fn run_stream_cycle(
    live_cycle: &LiveCycle<'_>,
    trigger: SyncTrigger,
    generation: u64,
) -> Option<StreamOutcome> {
    if run_cycle_and_notify(live_cycle, trigger).await == CycleOutcome::Stop {
        return Some(StreamOutcome::Stop);
    }
    (live_cycle.clients.generation() != generation).then_some(StreamOutcome::Reconnect)
}

/// The four `select!` arms above are the live loop's whole trigger taxonomy, and
/// each one passes its own — "which of these fired" is otherwise lost at the
/// call, and it is the first question every live-sync investigation asks.
pub(super) async fn run_cycle_and_notify(
    live_cycle: &LiveCycle<'_>,
    trigger: SyncTrigger,
) -> CycleOutcome {
    let no_progress = |_: crate::sync::SyncProgress| {};
    match cycle::run(
        live_cycle.state,
        live_cycle.cycle_gate,
        live_cycle.root,
        &no_progress,
        live_cycle.pre_write,
        &SyncRunJournal::new(live_cycle.journal.clone(), trigger),
        live_cycle.clients,
        live_cycle.root_guard,
    )
    .await
    {
        Ok(summary) => {
            live_cycle.listener.on_synced(summary);
            CycleOutcome::Continue
        }
        Err(error) => {
            let (outcome, message) = classify_cycle_error(&error);
            live_cycle.listener.on_cycle_error(message);
            outcome
        }
    }
}

fn classify_cycle_error(error: &SyncErrorKind) -> (CycleOutcome, String) {
    match error {
        SyncErrorKind::Auth(_) => (CycleOutcome::Stop, format!("auth: {}", error.message())),
        SyncErrorKind::CollectionGone(_) => (CycleOutcome::Stop, error.message()),
        // Nothing a retry changes: the person has to restore the account,
        // choose a region, or sign in again. Reconnecting would only meet the
        // same refusal every few seconds.
        SyncErrorKind::AccountPendingDeletion { .. }
        | SyncErrorKind::NoRegion
        | SyncErrorKind::SessionRevoked => (CycleOutcome::Stop, error.message()),
        // The folder is another build's: every later cycle would be refused the
        // same way, until the person picks another folder.
        SyncErrorKind::FolderRefused(_) => (CycleOutcome::Stop, error.message()),
        _ => (CycleOutcome::Continue, error.message()),
    }
}

async fn read_stream_events(
    response: &mut reqwest::Response,
    event_stream: &mut EventStream,
    read_idle_at: Instant,
) -> Result<Vec<String>, String> {
    match tokio::time::timeout_at(read_idle_at, response.chunk()).await {
        Ok(Ok(Some(bytes))) => Ok(event_stream.push(&bytes)),
        Ok(Ok(None)) => Err("read: event stream closed".into()),
        Ok(Err(error)) => Err(format!("read: {error}")),
        Err(_) => Err("read: event stream idle timeout".into()),
    }
}

fn schedule_remote_pull(events: &[String], remote_pull_at: &mut Option<Instant>) {
    if events
        .iter()
        .any(|event| event == "ready" || event == "change")
    {
        *remote_pull_at = Some(Instant::now() + REMOTE_CHANGE_DEBOUNCE);
    }
}

async fn wait_until_scheduled(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Recorder {
        errors: std::sync::Mutex<Vec<String>>,
        synced: mpsc::UnboundedSender<()>,
    }

    impl Recorder {
        fn new() -> (Self, mpsc::UnboundedReceiver<()>) {
            let (synced, synced_cycles) = mpsc::unbounded_channel();
            let recorder = Self {
                errors: std::sync::Mutex::default(),
                synced,
            };
            (recorder, synced_cycles)
        }
    }

    impl SyncSessionListener for Recorder {
        fn on_synced(&self, _summary: crate::sync::SyncSummary) {
            let _ = self.synced.send(());
        }
        fn on_connected(&self) {}
        fn on_error(&self, message: String) {
            self.errors.lock().unwrap().push(message);
        }
        fn on_stopped(&self) {}
    }

    /// A folder the shell's guard refuses ends live sync, whatever started the
    /// cycle: every later cycle would be refused the same way. The cycle read
    /// and wrote nothing, and the person is told why.
    #[tokio::test]
    async fn a_refused_root_stops_the_live_cycle_and_says_why() {
        let root = std::env::temp_dir().join(format!("futo-live-refused-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("note.md"), "body").unwrap();
        let state = Arc::new(Mutex::new(Some(ConnectedState::new(
            "http://127.0.0.1:1".into(),
            "token".into(),
            "user".into(),
            "collection".into(),
            [3; 32],
        ))));
        let cycle_gate = Arc::new(Mutex::new(()));
        let (listener, _synced_cycles) = Recorder::new();
        let journal = Journal::disabled();
        let clients = HttpClients::new().unwrap();
        let guard: Arc<RootGuard> = Arc::new(|_: &Path| Err("not your folder".to_owned()));
        let live_cycle = LiveCycle::new(
            &state,
            &cycle_gate,
            &root,
            &listener,
            &|_| {},
            &journal,
            &clients,
        )
        .guarded_by(Some(&guard));

        for trigger in [
            SyncTrigger::LiveCatchUp,
            SyncTrigger::LocalChange,
            SyncTrigger::RemoteChange,
            SyncTrigger::SafetyPoll,
        ] {
            assert_eq!(
                run_cycle_and_notify(&live_cycle, trigger).await,
                CycleOutcome::Stop
            );
        }

        assert_eq!(
            listener.errors.lock().unwrap().first().map(String::as_str),
            Some("not your folder")
        );
        let mut names: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["note.md"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Real time only bounds the wait; the cycle's own completion ends it.
    async fn drive_stream_through_one_cycle(
        stream: &mut (impl std::future::Future<Output = StreamOutcome> + Unpin),
        synced_cycles: &mut mpsc::UnboundedReceiver<()>,
    ) {
        tokio::select! {
            _ = stream => panic!("the stream ended before its cycle finished"),
            synced = tokio::time::timeout(Duration::from_secs(5), synced_cycles.recv()) => {
                synced.expect("the cycle did not finish").unwrap();
            }
        }
    }

    /// Moves the clock to a fixed instant, so the real time spent on TLS does not add up.
    async fn advance_clock_to(instant: Instant) {
        tokio::time::pause();
        tokio::time::advance(instant.saturating_duration_since(Instant::now())).await;
        tokio::time::resume();
    }

    #[tokio::test]
    async fn an_open_stream_reconnects_once_its_root_is_removed() {
        use crate::tls::test_support::{
            file_backed_trust, private_authority, remove_trusted_root, serve_https,
        };

        let authority = private_authority("futo notes live trust authority");
        let (address, _) = serve_https(&authority).await;
        let (trust_path, verifier) = file_backed_trust(&authority);
        let clients = HttpClients::with_verifier(Some(verifier)).unwrap();
        let connected = ConnectedState::new(
            format!("https://{address}"),
            "token".into(),
            "user".into(),
            "collection".into(),
            [3; 32],
        );
        let root = std::env::temp_dir().join(format!("futo-live-trust-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&root).unwrap();
        let http = super::super::super::connect::client(&clients, &connected).unwrap();
        let generation = http.pool_generation();
        let response = http.events().await.unwrap();
        let state = Arc::new(Mutex::new(Some(connected)));
        let cycle_gate = Arc::new(Mutex::new(()));
        let (listener, _synced_cycles) = Recorder::new();
        let no_pre_write = |_: &str| {};
        let journal = Journal::disabled();
        let (_cancel_sender, mut cancel) = mpsc::channel(1);
        let (note_changed_sender, mut note_changed) = mpsc::channel(1);
        let mut schedule = LiveSchedule::start().await;
        let live_cycle = LiveCycle::new(
            &state,
            &cycle_gate,
            &root,
            &listener,
            &no_pre_write,
            &journal,
            &clients,
        );
        let stream = run_connected_stream(
            response,
            generation,
            &live_cycle,
            &mut cancel,
            &mut note_changed,
            &mut schedule,
        );
        tokio::pin!(stream);

        assert!(
            tokio::time::timeout(Duration::from_millis(500), &mut stream)
                .await
                .is_err(),
            "a trusted stream must stay open"
        );

        remove_trusted_root(&trust_path);
        note_changed_sender.send(()).await.unwrap();

        let outcome = tokio::time::timeout(Duration::from_secs(10), &mut stream)
            .await
            .expect("the stream must end once its root is removed");
        assert!(matches!(outcome, StreamOutcome::Reconnect));
        assert_eq!(clients.generation(), generation + 1);
        let errors = listener.errors.lock().unwrap().clone();
        assert!(
            errors
                .iter()
                .any(|error| error.contains("invalid peer certificate")),
            "expected a certificate rejection, got: {errors:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn safety_polls_do_not_postpone_the_stalled_stream_watchdog() {
        use crate::tls::test_support::{
            file_backed_trust, private_authority, serve_https_replying,
        };

        let authority = private_authority("stalled live stream authority");
        let (address, _, _) = serve_https_replying(&authority, 200, r#"{"objects":[]}"#).await;
        let (_, verifier) = file_backed_trust(&authority);
        let clients = HttpClients::with_verifier(Some(verifier)).unwrap();
        let connected = ConnectedState::new(
            format!("https://{address}"),
            "token".into(),
            "user".into(),
            "collection".into(),
            [3; 32],
        );
        let root = std::env::temp_dir().join(format!("futo-live-stall-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&root).unwrap();
        let http = super::super::super::connect::client(&clients, &connected).unwrap();
        let response = http.events().await.unwrap();
        let state = Arc::new(Mutex::new(Some(connected)));
        let cycle_gate = Arc::new(Mutex::new(()));
        let (listener, mut synced_cycles) = Recorder::new();
        let journal = Journal::disabled();
        let live_cycle = LiveCycle::new(
            &state,
            &cycle_gate,
            &root,
            &listener,
            &|_| {},
            &journal,
            &clients,
        );
        let (_cancel_sender, mut cancel) = mpsc::channel(1);
        let (_note_changed_sender, mut note_changed) = mpsc::channel(1);
        let mut schedule = LiveSchedule::start().await;
        let stream = run_connected_stream(
            response,
            http.pool_generation(),
            &live_cycle,
            &mut cancel,
            &mut note_changed,
            &mut schedule,
        );
        tokio::pin!(stream);

        // The stream reads its only chunk, the `ready` event, once the catch-up cycle is
        // done and before the pull that the event schedules has finished.
        drive_stream_through_one_cycle(&mut stream, &mut synced_cycles).await;
        let catch_up_finished = Instant::now();
        drive_stream_through_one_cycle(&mut stream, &mut synced_cycles).await;
        let ready_pull_finished = Instant::now();

        // Run the safety poll late, so the one after it falls past the watchdog's deadline.
        advance_clock_to(catch_up_finished + Duration::from_secs(60)).await;
        drive_stream_through_one_cycle(&mut stream, &mut synced_cycles).await;

        advance_clock_to(catch_up_finished + Duration::from_secs(89)).await;
        assert!(
            tokio::time::timeout(Duration::ZERO, &mut stream)
                .await
                .is_err(),
            "a stream silent for under 90 s stays open"
        );

        advance_clock_to(ready_pull_finished + Duration::from_secs(91)).await;
        let outcome = tokio::time::timeout(Duration::ZERO, &mut stream).await;
        assert!(matches!(outcome, Ok(StreamOutcome::Reconnect)));
        assert_eq!(
            listener.errors.lock().unwrap().last().map(String::as_str),
            Some("read: event stream idle timeout"),
        );
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn auth_cycle_errors_stop_and_emit_reauthentication_signal() {
        let (outcome, message) = classify_cycle_error(&SyncErrorKind::Auth(
            "HTTP 401: session expired or invalid".into(),
        ));

        assert_eq!(outcome, CycleOutcome::Stop);
        assert_eq!(message, "auth: HTTP 401: session expired or invalid");
    }

    #[test]
    fn collection_gone_stops_but_transient_http_errors_continue() {
        let (gone_outcome, gone_message) = classify_cycle_error(&SyncErrorKind::CollectionGone(
            "HTTP 404: collection not found".into(),
        ));
        assert_eq!(gone_outcome, CycleOutcome::Stop);
        assert_eq!(
            gone_message,
            "collection-gone: HTTP 404: collection not found"
        );

        let (http_outcome, http_message) =
            classify_cycle_error(&SyncErrorKind::Http("HTTP 500: unavailable".into()));
        assert_eq!(http_outcome, CycleOutcome::Continue);
        assert_eq!(http_message, "HTTP 500: unavailable");
    }
}
