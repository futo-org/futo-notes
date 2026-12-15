use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use futo_notes_store::LocalNoteStore;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

use crate::openrouter::Message;
use crate::run::{self, Start};
use crate::{
    proposal, AgentConfig, AgentError, AgentEvent, Conversation, ConversationSummary,
    ProposalStatus, RunEnd, TranscriptItem, UndoReport,
};

pub trait AgentListener: Send + Sync {
    /// Called on an agent runtime worker, in event order, never while the session's
    /// state lock is held. Must not block.
    fn on_event(&self, event: AgentEvent);

    /// Called before an approved proposal changes the vault, with the conversation as it
    /// stands then (applying), and again after each operation lands, with how many had
    /// recorded in it; on a blocking thread, never while the state lock is held. Write it
    /// where the conversation is kept and return Ok once it is written: if the app dies
    /// mid-apply, reopening the last snapshot reports what landed. Err (not
    /// written, or the conversation is gone) before the first change cancels the apply; the
    /// proposal waits for approval again. Err later stops the apply there. The calls after a
    /// change run under the note store's lock. Must not call back into the session or the store.
    fn save_before_apply(
        &self,
        conversation_id: String,
        conversation_json: String,
    ) -> Result<(), String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Idle,
    Running,
    AwaitingApproval,
    Applying,
    Paused,
}

#[derive(Clone)]
pub struct AgentSession {
    inner: Arc<Inner>,
}

pub(crate) struct Inner {
    pub(crate) store: Arc<LocalNoteStore>,
    pub(crate) listener: Arc<dyn AgentListener>,
    runtime: tokio::runtime::Handle,
    pub(crate) client: OnceLock<reqwest::Client>,
    /// fetch_page's client: its own resolver and redirect handling.
    pub(crate) web_client: OnceLock<reqwest::Client>,
    pub(crate) routing: crate::openrouter::routing::RoutingCache,
    state: Mutex<State>,
    /// While a proposal applies: its id and how many operations had landed at the newest save
    /// the apply asked for. `export` writes it into the proposal's record, so a shell save of
    /// the live conversation during the apply never drops it. Its own lock,
    /// never held while taking the state lock, since the apply sets it under the store gate.
    landed: Mutex<Option<(String, u32)>>,
}

impl Inner {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_landed(&self, landed: Option<(String, u32)>) {
        *self.landed.lock().unwrap_or_else(PoisonError::into_inner) = landed;
    }
}

/// Everything a run task or a public call reads or changes, under one lock.
pub(crate) struct State {
    pub(crate) conv: Conversation,
    pub(crate) config: Option<AgentConfig>,
    /// Drained in order by the one emitter task, so queue order is state order.
    events: mpsc::UnboundedSender<AgentEvent>,
    /// Some while a run task exists.
    pub(crate) run: Option<RunControl>,
    runs_started: u64,
    /// Proposals whose undo is in flight (in memory only).
    undoing: Vec<String>,
}

pub(crate) struct RunControl {
    pub(crate) id: u64,
    cancel: watch::Sender<bool>,
    /// Set by `stop`: how the run should end.
    stop: Option<RunEnd>,
}

impl State {
    pub(crate) fn emit(&self, event: AgentEvent) {
        let _ = self.events.send(event);
    }

    pub(crate) fn stop_requested(&self) -> Option<RunEnd> {
        self.run.as_ref().and_then(|run| run.stop.clone())
    }

    /// The task is over: sets the phase, forgets the run and emits `Finished` if given.
    pub(crate) fn end_run(&mut self, phase: Phase, end: Option<RunEnd>) {
        self.conv.phase = phase;
        self.run = None;
        if end == Some(RunEnd::Interrupted) {
            self.conv.mark_interrupted();
        }
        self.conv.touch();
        if let Some(end) = end {
            self.emit(AgentEvent::Finished { end });
        }
    }

    /// Decides the pending proposal (`Conversation::decide`) and emits `ToolCallFinished`.
    /// False when nothing is pending.
    pub(crate) fn decide(&mut self, status: ProposalStatus, result: String) -> bool {
        let Some(call_id) = self.conv.decide(status, &result) else {
            return false;
        };
        self.emit(AgentEvent::ToolCallFinished { call_id, result });
        true
    }
}

impl AgentSession {
    /// Shares `store` (the shell's own engine instance). Run tasks are spawned on `runtime`.
    /// Blocking only for a conversation saved mid-apply, whose proposal's notes it reads.
    pub fn open(
        store: Arc<LocalNoteStore>,
        conversation: Conversation,
        listener: Arc<dyn AgentListener>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        let mut conv = conversation;
        conv.recover_apply(&store);
        conv.repair();
        let (events, mut queue) = mpsc::unbounded_channel::<AgentEvent>();
        let emitter = listener.clone();
        runtime.spawn(async move {
            while let Some(event) = queue.recv().await {
                emitter.on_event(event);
            }
        });
        let state = State {
            conv,
            config: None,
            events,
            run: None,
            runs_started: 0,
            undoing: Vec::new(),
        };
        Self {
            inner: Arc::new(Inner {
                store,
                listener,
                runtime,
                client: OnceLock::new(),
                web_client: OnceLock::new(),
                routing: Default::default(),
                state: Mutex::new(state),
                landed: Mutex::new(None),
            }),
        }
    }

    pub fn set_config(&self, config: AgentConfig) {
        self.inner.lock().config = Some(config);
    }

    /// Idle or Paused only. Appends the user message and starts a run. Returns at once.
    pub fn send(&self, text: String) -> Result<(), AgentError> {
        // Scanned before the lock: a long message must not hold up the session.
        let urls: Vec<String> = crate::web::urls_in(&text).collect();
        let mut st = self.inner.lock();
        if !matches!(st.conv.phase, Phase::Idle | Phase::Paused) {
            return Err(AgentError::Busy);
        }
        configured(&st)?;
        st.conv.flush_notes();
        st.conv.title_from_first_message(&text);
        st.conv.seen_urls.extend(urls);
        st.conv.history.push(Message::User {
            content: text.clone(),
        });
        st.conv.transcript.push(TranscriptItem::User { text });
        st.conv.calls_this_run = 0;
        self.start(&mut st, Phase::Running, Start::Loop);
        Ok(())
    }

    /// AwaitingApproval only. Applies on the runtime; continues the run. Returns at once.
    pub fn approve(&self) -> Result<(), AgentError> {
        let mut st = self.inner.lock();
        if st.conv.phase != Phase::AwaitingApproval || st.conv.pending.is_none() {
            return Err(AgentError::NotAwaitingApproval);
        }
        configured(&st)?;
        self.start(&mut st, Phase::Applying, Start::Apply);
        Ok(())
    }

    pub fn reject(&self, reason: Option<String>) -> Result<(), AgentError> {
        let mut st = self.inner.lock();
        if st.conv.phase != Phase::AwaitingApproval || st.conv.pending.is_none() {
            return Err(AgentError::NotAwaitingApproval);
        }
        configured(&st)?;
        let result = proposal::rejected_result(reason.as_deref());
        st.decide(ProposalStatus::Rejected { reason }, result);
        self.start(&mut st, Phase::Running, Start::Loop);
        Ok(())
    }

    /// Continue after the 50-call pause, or retry after a failure/stop/interruption:
    /// re-issues the model call from the committed history. Idle/Paused and the history
    /// ends with a user or tool message.
    pub fn resume(&self) -> Result<(), AgentError> {
        let mut st = self.inner.lock();
        match st.conv.phase {
            Phase::Idle | Phase::Paused => {}
            Phase::Running | Phase::Applying => return Err(AgentError::Busy),
            Phase::AwaitingApproval => return Err(AgentError::NotResumable),
        }
        if !matches!(
            st.conv.history.last(),
            Some(Message::User { .. } | Message::Tool { .. })
        ) {
            return Err(AgentError::NotResumable);
        }
        configured(&st)?;
        if st.conv.phase == Phase::Paused {
            st.conv.calls_this_run = 0;
        }
        self.start(&mut st, Phase::Running, Start::Loop);
        Ok(())
    }

    /// Cancels the run at once, mid-stream included. `interrupted` marks the end as
    /// Interrupted (app suspension) instead of Stopped. No-op when nothing runs.
    pub fn stop(&self, interrupted: bool) {
        let end = if interrupted {
            RunEnd::Interrupted
        } else {
            RunEnd::Stopped
        };
        let mut st = self.inner.lock();
        match st.conv.phase {
            Phase::Running | Phase::Applying => {
                if let Some(run) = st.run.as_mut() {
                    run.stop = Some(end);
                    let _ = run.cancel.send(true);
                }
            }
            Phase::AwaitingApproval => {
                st.decide(ProposalStatus::Dismissed, proposal::dismissed_result());
                st.end_run(Phase::Idle, Some(end));
            }
            Phase::Idle | Phase::Paused => {}
        }
    }

    /// Blocking (store I/O). Not on a runtime worker. Idle/Paused/AwaitingApproval only.
    pub fn undo(&self, proposal_id: &str) -> Result<UndoReport, AgentError> {
        let record = {
            let mut st = self.inner.lock();
            if matches!(st.conv.phase, Phase::Running | Phase::Applying) {
                return Err(AgentError::Busy);
            }
            let busy = st.undoing.iter().any(|id| id == proposal_id);
            let record = st
                .conv
                .record_mut(proposal_id)
                .ok_or(AgentError::UnknownProposal)?;
            if busy || !matches!(record.status, ProposalStatus::Applied { .. }) {
                return Err(AgentError::NotUndoable);
            }
            let undo = record.undo.clone().ok_or(AgentError::NotUndoable)?;
            st.undoing.push(proposal_id.to_owned());
            undo
        };
        let undone = proposal::undo(&self.inner.store, proposal_id, &record);
        let mut st = self.inner.lock();
        st.undoing.retain(|id| id != proposal_id);
        let skipped = undone.report.skipped.clone();
        st.conv
            .set_proposal_status(proposal_id, ProposalStatus::Undone { skipped });
        for id in &undone.forget {
            st.conv.seen.remove(id);
        }
        st.conv.notes_for_model.push(undone.model_note);
        let text = undo_notice(&undone.report);
        st.conv.transcript.push(TranscriptItem::Notice { text });
        st.conv.touch();
        Ok(undone.report)
    }

    pub fn phase(&self) -> Phase {
        self.inner.lock().conv.phase
    }

    pub fn transcript(&self) -> Vec<TranscriptItem> {
        self.inner.lock().conv.transcript.clone()
    }

    /// Conversation JSON, version 1. During an apply it carries the operations landed so far,
    /// as the apply's own saves do. A shell that saves both must write this export and the
    /// apply's saves (`save_before_apply`) one at a time, taking the export inside that turn:
    /// then a save never replaces a newer count.
    pub fn export(&self) -> String {
        let mut st = self.inner.lock();
        let landed = self
            .inner
            .landed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some((id, landed)) = landed.filter(|_| st.conv.phase == Phase::Applying) else {
            return st.conv.to_json();
        };
        let Some(record) = st.conv.record_mut(&id) else {
            return st.conv.to_json();
        };
        record.landed = Some(landed);
        let json = st.conv.to_json();
        if let Some(record) = st.conv.record_mut(&id) {
            record.landed = None;
        }
        json
    }

    pub fn summary(&self) -> ConversationSummary {
        self.inner.lock().conv.summary()
    }

    /// prompt + completion tokens of the last finished model call.
    pub fn context_tokens(&self) -> Option<u64> {
        self.inner.lock().conv.last_context_tokens
    }

    /// Blocking (snapshot). `[[target]]` -> note id via futo_notes_model::resolve_wikilink.
    pub fn resolve_link(&self, target: &str) -> Option<String> {
        let ids: Vec<String> = self
            .inner
            .store
            .snapshot()
            .ok()?
            .notes
            .into_iter()
            .map(|note| note.id)
            .collect();
        futo_notes_model::resolve_wikilink(target, &ids)
    }

    /// Sets `phase` and spawns the run task. The cancel sender is stored first, so a `stop`
    /// issued straight after always reaches the task.
    fn start(&self, st: &mut State, phase: Phase, start: Start) {
        let (cancel, receiver) = watch::channel(false);
        st.runs_started += 1;
        let id = st.runs_started;
        st.run = Some(RunControl {
            id,
            cancel,
            stop: None,
        });
        st.conv.phase = phase;
        st.conv.touch();
        let inner = self.inner.clone();
        self.inner
            .runtime
            .spawn(run::run(inner, receiver, start, id));
    }
}

fn configured(st: &State) -> Result<(), AgentError> {
    match &st.config {
        Some(config) if !config.api_key.is_empty() && !config.model.is_empty() => Ok(()),
        _ => Err(AgentError::NotConfigured),
    }
}

fn undo_notice(report: &UndoReport) -> String {
    let mut text = if report.undone.is_empty() {
        "Nothing was undone.".to_owned()
    } else {
        format!("Undone: {}.", report.undone.join(", "))
    };
    if !report.skipped.is_empty() {
        let ids: Vec<&str> = report.skipped.iter().map(|s| s.id.as_str()).collect();
        text.push_str(&format!(
            " Skipped because they changed since: {}.",
            ids.join(", ")
        ));
    }
    text
}
