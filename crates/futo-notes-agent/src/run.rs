//! The run loop: model call -> tools -> next call; the call-limit pause; cancellation;
//! approval/rejection continuation.
use std::sync::Arc;

use serde_json::json;
use tokio::sync::watch;

use crate::conversation::{PendingApproval, ProposalRecord, CANCELLED_RESULT};
use crate::openrouter::{
    self, request, Message, ModelTurn, StreamDelta, ToolCall, TurnError, WireFunction, WireToolCall,
};
use crate::proposal::{self, Proposal};
use crate::session::{Inner, Phase, State};
use crate::{
    prompt, tools, web, AgentEvent, Failure, FailureKind, ProposalStatus, ProposalView, ReplyEnd,
    RunEnd, TranscriptItem,
};

const NOT_SHOWN: &str = r#"{"status":"not_shown","reason":"Only one proposal can wait for approval at a time. Propose this again after the user has decided on the first one."}"#;

/// What a run task does first.
pub(crate) enum Start {
    Loop,
    Apply,
}

enum Flow {
    Next,
    End,
}

/// The tool batch of the last committed assistant message, until it is committed.
struct Batch {
    call_ids: Vec<String>,
    results: Vec<Option<String>>,
    proposal: Option<ProposalView>,
}

enum Outcome {
    Text(String, Option<(String, String)>),
    /// A web tool's result and the URLs it showed the model.
    Web(String, Vec<String>),
    Proposal(Proposal),
}

pub(crate) async fn run(
    inner: Arc<Inner>,
    mut cancel: watch::Receiver<bool>,
    start: Start,
    id: u64,
) {
    let _guard = Guard {
        inner: inner.clone(),
        id,
    };
    if let Start::Apply = start {
        if let Flow::End = apply(&inner).await {
            return;
        }
    }
    while let Flow::Next = model_call(&inner, &mut cancel).await {}
}

/// Loop steps 1-8: one model call, then the tool batch if the turn has calls.
async fn model_call(inner: &Arc<Inner>, cancel: &mut watch::Receiver<bool>) -> Flow {
    let (config, history) = {
        let mut st = inner.lock();
        if st.stop_requested().is_some() {
            return stopped_cleanup(&mut st, None, None);
        }
        st.conv.flush_notes();
        let Some(config) = st.config.clone() else {
            return fail(&mut st, None, other("no key or model is set"));
        };
        if st.conv.calls_this_run >= config.call_limit {
            let calls = st.conv.calls_this_run;
            st.conv.transcript.push(TranscriptItem::Paused { calls });
            st.emit(AgentEvent::PausedAtCallLimit { calls });
            st.end_run(Phase::Paused, None);
            return Flow::End;
        }
        (config, st.conv.history.clone())
    };
    let client = match client(inner) {
        Ok(client) => client,
        Err(failure) => return fail(&mut inner.lock(), None, failure),
    };
    let store = inner.store.clone();
    let Some(folders) = blocking(cancel, move || store.snapshot().folders).await else {
        return stopped_cleanup(&mut inner.lock(), None, None);
    };
    let system = prompt::system_message(config.system_prompt.as_deref(), &config.today, &folders);
    let web = !config.searxng_url.trim().is_empty();
    let body = request::chat_body(&config, &system, &history, &tools::definitions(web));
    let reply = {
        let mut st = inner.lock();
        st.conv.model = Some(config.model.clone());
        st.conv.transcript.push(TranscriptItem::Reply {
            text: String::new(),
            reasoning: String::new(),
            usage: None,
            end: ReplyEnd::Streaming,
        });
        st.conv.transcript.len() - 1
    };
    let mut on_delta = |delta: StreamDelta| append_delta(&mut inner.lock(), reply, delta);
    let result = openrouter::stream_turn(
        &client,
        &config.base_url,
        &config.api_key,
        body,
        cancel,
        &mut on_delta,
    )
    .await;
    let calls = {
        let mut st = inner.lock();
        let turn = match result {
            _ if st.stop_requested().is_some() => {
                return stopped_cleanup(&mut st, Some(reply), None)
            }
            Err(TurnError::Cancelled) => return stopped_cleanup(&mut st, Some(reply), None),
            Err(TurnError::Failed(failure)) => return fail(&mut st, Some(reply), failure),
            Ok(turn) => turn,
        };
        let calls = commit_turn(&mut st, reply, turn);
        if calls.is_empty() {
            st.end_run(Phase::Idle, Some(RunEnd::Completed));
            return Flow::End;
        }
        calls
    };
    run_batch(inner, cancel, calls).await
}

/// Loop step 9-10: every call in order, then commit or hold the batch for approval.
async fn run_batch(
    inner: &Arc<Inner>,
    cancel: &mut watch::Receiver<bool>,
    calls: Vec<ToolCall>,
) -> Flow {
    let mut batch = Batch {
        call_ids: calls.iter().map(|call| call.id.clone()).collect(),
        results: vec![None; calls.len()],
        proposal: None,
    };
    for (slot, call) in calls.into_iter().enumerate() {
        {
            let mut st = inner.lock();
            if st.stop_requested().is_some() || *cancel.borrow() {
                return stopped_cleanup(&mut st, None, Some(batch));
            }
            st.conv.transcript.push(TranscriptItem::ToolCall {
                call_id: call.id.clone(),
                name: call.name.clone(),
                arguments: call.arguments.clone(),
                result: None,
            });
            st.emit(AgentEvent::ToolCallStarted {
                call_id: call.id.clone(),
                name: call.name.clone(),
                arguments: call.arguments.clone(),
            });
        }
        let outcome = call_tool(inner, cancel, &call, batch.proposal.is_some()).await;
        let mut st = inner.lock();
        let outcome = match outcome {
            Some(outcome) if st.stop_requested().is_none() => outcome,
            _ => return stopped_cleanup(&mut st, None, Some(batch)),
        };
        match outcome {
            Outcome::Text(result, seen) => {
                if let Some((id, text)) = seen {
                    st.conv.seen.insert(id, text);
                }
                finish_call(&mut st, &mut batch, slot, call.id, result);
            }
            Outcome::Web(result, urls) => {
                st.conv.seen_urls.extend(urls);
                finish_call(&mut st, &mut batch, slot, call.id, result);
            }
            Outcome::Proposal(proposal) => {
                let view = proposal.view();
                st.conv.next_proposal += 1;
                st.conv.proposals.push(ProposalRecord {
                    proposal,
                    status: ProposalStatus::Pending,
                    call_id: call.id,
                    undo: None,
                });
                st.conv.transcript.push(TranscriptItem::Proposal {
                    proposal: view.clone(),
                    status: ProposalStatus::Pending,
                });
                batch.proposal = Some(view);
            }
        }
    }
    let mut st = inner.lock();
    if st.stop_requested().is_some() {
        return stopped_cleanup(&mut st, None, Some(batch));
    }
    let Some(view) = batch.proposal else {
        st.conv.commit_batch(&batch.call_ids, batch.results);
        return Flow::Next;
    };
    st.conv.pending = Some(PendingApproval {
        proposal_id: view.id.clone(),
        call_ids: batch.call_ids,
        results: batch.results,
    });
    st.emit(AgentEvent::ProposalAwaitingApproval { proposal: view });
    st.end_run(Phase::AwaitingApproval, None);
    Flow::End
}

/// Records a text result in the batch and the transcript.
fn finish_call(st: &mut State, batch: &mut Batch, slot: usize, call_id: String, result: String) {
    batch.results[slot] = Some(result.clone());
    st.conv.set_tool_result(&call_id, &result);
    st.emit(AgentEvent::ToolCallFinished { call_id, result });
}

/// One tool call's result. None when the run was cancelled while it ran.
async fn call_tool(
    inner: &Arc<Inner>,
    cancel: &mut watch::Receiver<bool>,
    call: &ToolCall,
    proposal_pending: bool,
) -> Option<Outcome> {
    let arguments = if call.arguments.trim().is_empty() {
        "{}".to_owned()
    } else {
        call.arguments.clone()
    };
    if let Err(error) =
        serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&arguments)
    {
        let message = format!("arguments are not valid JSON: {error}");
        return Some(Outcome::Text(json!({ "error": message }).to_string(), None));
    }
    let store = inner.store.clone();
    let name = call.name.clone();
    match name.as_str() {
        tools::SEARCH | tools::LIST | tools::READ => {
            let read = move || tools::run_read_tool(&store, &name, &arguments);
            let outcome = blocking(cancel, read).await?;
            Some(Outcome::Text(outcome.result, outcome.seen))
        }
        tools::WEB_SEARCH | tools::FETCH_PAGE => web_tool(inner, cancel, &name, &arguments).await,
        tools::PROPOSE if proposal_pending => Some(Outcome::Text(NOT_SHOWN.to_owned(), None)),
        tools::PROPOSE => {
            let (seen, number) = {
                let st = inner.lock();
                (st.conv.seen.clone(), st.conv.next_proposal)
            };
            let check = move || proposal::validate(&store, &arguments, &seen, format!("p{number}"));
            match blocking(cancel, check).await? {
                Ok(proposal) => Some(Outcome::Proposal(proposal)),
                Err(errors) => Some(Outcome::Text(proposal::invalid_result(&errors), None)),
            }
        }
        other => {
            let message = format!("unknown tool {other}");
            Some(Outcome::Text(json!({ "error": message }).to_string(), None))
        }
    }
}

/// web_search or fetch_page. Refused when no search server is set, as the tools were not
/// offered then (a conversation from a build that had them).
async fn web_tool(
    inner: &Arc<Inner>,
    cancel: &mut watch::Receiver<bool>,
    name: &str,
    arguments: &str,
) -> Option<Outcome> {
    let done = |outcome: web::WebOutcome| Some(Outcome::Web(outcome.result, outcome.urls));
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
    let base = {
        let st = inner.lock();
        st.config
            .as_ref()
            .map(|config| config.searxng_url.trim().to_owned())
    }
    .unwrap_or_default();
    if base.is_empty() {
        return done(web::WebOutcome::error(format!("{name} is not available")));
    }
    if name == tools::WEB_SEARCH {
        let client = match client(inner) {
            Ok(client) => client,
            Err(failure) => return done(web::WebOutcome::error(failure.detail)),
        };
        let outcome = cancellable(cancel, web::search(&client, &base, &args)).await?;
        return done(outcome);
    }
    let request = web::fetch_request(&args, &inner.lock().conv.seen_urls);
    let request = match request {
        Ok(request) => request,
        Err(message) => return done(web::WebOutcome::error(message)),
    };
    let client = match web_client(inner) {
        Ok(client) => client,
        Err(message) => return done(web::WebOutcome::error(message)),
    };
    let fetch = web::fetch_page(&client, request, web::is_public);
    done(cancellable(cancel, fetch).await?)
}

/// The approve continuation: apply the pending proposal, record it, then continue or stop.
async fn apply(inner: &Arc<Inner>) -> Flow {
    let (proposal, conversation_id, snapshot) = {
        let mut st = inner.lock();
        let pending_id = st.conv.pending.as_ref().map(|p| p.proposal_id.clone());
        match pending_id.and_then(|id| st.conv.record_mut(&id).map(|r| r.proposal.clone())) {
            Some(proposal) => (proposal, st.conv.id.clone(), st.conv.to_json()),
            None => return fail(&mut st, None, other("no proposal is waiting for approval")),
        }
    };
    let (store, listener) = (inner.store.clone(), inner.listener.clone());
    let task = tokio::task::spawn_blocking(move || {
        // Durable before the first change lands: a kill mid-apply reopens from this.
        listener.save_before_apply(conversation_id, snapshot);
        let applied = proposal::apply(&store, &proposal);
        (proposal.id, applied)
    });
    let (id, applied) = match task.await {
        Ok(done) => done,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    };
    let mut st = inner.lock();
    if let Some(record) = st.conv.record_mut(&id) {
        record.undo = Some(applied.undo);
    }
    for (note, text) in applied.seen {
        match text {
            Some(text) => st.conv.seen.insert(note, text),
            None => st.conv.seen.remove(&note),
        };
    }
    st.emit(AgentEvent::ProposalApplied {
        proposal_id: id,
        mutations: applied.mutations,
        applied: applied.applied,
        total: applied.total,
        failure: applied.failure.clone(),
    });
    let status = ProposalStatus::Applied {
        applied: applied.applied,
        total: applied.total,
        failure: applied.failure.clone(),
    };
    st.decide(status, applied.tool_result);
    if let Some(end) = st.stop_requested() {
        st.end_run(Phase::Idle, Some(end));
        return Flow::End;
    }
    if applied.failure.is_some() {
        st.end_run(Phase::Idle, Some(RunEnd::Completed));
        return Flow::End;
    }
    st.conv.phase = Phase::Running;
    Flow::Next
}

/// Step 7: commit the assistant message, close the transcript reply, report usage.
fn commit_turn(st: &mut State, reply: usize, turn: ModelTurn) -> Vec<ToolCall> {
    let tool_calls: Vec<WireToolCall> = turn
        .tool_calls
        .iter()
        .map(|call| WireToolCall {
            id: call.id.clone(),
            kind: "function".to_owned(),
            function: WireFunction {
                name: call.name.clone(),
                arguments: call.arguments.clone(),
            },
        })
        .collect();
    let content = if turn.content.is_empty() && !tool_calls.is_empty() {
        None
    } else {
        Some(turn.content.clone())
    };
    st.conv.history.push(Message::Assistant {
        content,
        reasoning: (!turn.reasoning.is_empty()).then(|| turn.reasoning.clone()),
        reasoning_details: turn.reasoning_details,
        tool_calls,
    });
    if let Some(TranscriptItem::Reply {
        text,
        reasoning,
        usage,
        end,
    }) = st.conv.transcript.get_mut(reply)
    {
        *text = turn.content;
        *reasoning = turn.reasoning;
        *usage = Some(turn.usage.clone());
        *end = ReplyEnd::Complete;
    }
    st.conv.last_context_tokens = Some(turn.usage.prompt_tokens + turn.usage.completion_tokens);
    st.conv.calls_this_run += 1;
    st.emit(AgentEvent::Usage(turn.usage));
    turn.tool_calls
}

fn append_delta(st: &mut State, reply: usize, delta: StreamDelta) {
    let Some(TranscriptItem::Reply {
        text, reasoning, ..
    }) = st.conv.transcript.get_mut(reply)
    else {
        return;
    };
    let event = match delta {
        StreamDelta::Text(delta) => {
            text.push_str(&delta);
            AgentEvent::ReplyText { delta }
        }
        StreamDelta::Reasoning(delta) => {
            reasoning.push_str(&delta);
            AgentEvent::ReasoningText { delta }
        }
    };
    st.emit(event);
}

/// Loop step 6: the partial reply is kept in the transcript only; nothing is retried.
fn fail(st: &mut State, reply: Option<usize>, failure: Failure) -> Flow {
    set_reply_end(st, reply, ReplyEnd::Failed);
    st.conv
        .transcript
        .push(TranscriptItem::Failure(failure.clone()));
    st.emit(AgentEvent::Error(failure));
    st.end_run(Phase::Idle, Some(RunEnd::Failed));
    Flow::End
}

/// The partial reply ends Stopped/Interrupted and an open batch is answered as cancelled,
/// so the history stays sendable.
fn stopped_cleanup(st: &mut State, reply: Option<usize>, batch: Option<Batch>) -> Flow {
    let end = st.stop_requested().unwrap_or(RunEnd::Stopped);
    let reply_end = if end == RunEnd::Interrupted {
        ReplyEnd::Interrupted
    } else {
        ReplyEnd::Stopped
    };
    set_reply_end(st, reply, reply_end);
    if let Some(mut batch) = batch {
        if let Some(view) = &batch.proposal {
            st.conv
                .set_proposal_status(&view.id, ProposalStatus::Dismissed);
        }
        for (slot, call_id) in batch.call_ids.iter().enumerate() {
            if batch.results[slot].is_none() {
                batch.results[slot] = Some(CANCELLED_RESULT.to_owned());
                if st.conv.set_tool_result(call_id, CANCELLED_RESULT) {
                    st.emit(AgentEvent::ToolCallFinished {
                        call_id: call_id.clone(),
                        result: CANCELLED_RESULT.to_owned(),
                    });
                }
            }
        }
        st.conv.commit_batch(&batch.call_ids, batch.results);
    }
    st.end_run(Phase::Idle, Some(end));
    Flow::End
}

fn set_reply_end(st: &mut State, reply: Option<usize>, to: ReplyEnd) {
    let item = reply.and_then(|at| st.conv.transcript.get_mut(at));
    if let Some(TranscriptItem::Reply { end, .. }) = item {
        if *end == ReplyEnd::Streaming {
            *end = to;
        }
    }
}

fn client(inner: &Inner) -> Result<reqwest::Client, Failure> {
    if let Some(client) = inner.client.get() {
        return Ok(client.clone());
    }
    let client = openrouter::http_client()?;
    let _ = inner.client.set(client.clone());
    Ok(client)
}

fn web_client(inner: &Inner) -> Result<reqwest::Client, String> {
    if let Some(client) = inner.web_client.get() {
        return Ok(client.clone());
    }
    let client = web::fetch_client(web::is_public)?;
    let _ = inner.web_client.set(client.clone());
    Ok(client)
}

/// Awaits `work` unless the run is cancelled first (None).
async fn cancellable<T>(
    cancel: &mut watch::Receiver<bool>,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    if *cancel.borrow() {
        return None;
    }
    tokio::select! {
        biased;
        _ = cancel.changed() => None,
        done = work => Some(done),
    }
}

/// Runs blocking store work off the runtime; None when the run is cancelled first.
async fn blocking<T, F>(cancel: &mut watch::Receiver<bool>, work: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    if *cancel.borrow() {
        return None;
    }
    let task = tokio::task::spawn_blocking(work);
    tokio::select! {
        biased;
        _ = cancel.changed() => None,
        done = task => match done {
            Ok(value) => Some(value),
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => None,
        },
    }
}

fn other(detail: &str) -> Failure {
    Failure {
        kind: FailureKind::Other,
        status: None,
        detail: detail.to_owned(),
    }
}

/// If the task ends without recording an end (a panic, or the runtime shutting down), the
/// conversation is repaired as for an import and the run reports `Failed`.
struct Guard {
    inner: Arc<Inner>,
    id: u64,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut st = self.inner.lock();
        if st.run.as_ref().is_none_or(|run| run.id != self.id) {
            return;
        }
        st.conv.recover_apply(&self.inner.store);
        st.conv.repair();
        let failure = other("the agent stopped unexpectedly");
        st.conv
            .transcript
            .push(TranscriptItem::Failure(failure.clone()));
        st.emit(AgentEvent::Error(failure));
        let phase = st.conv.phase;
        st.end_run(phase, Some(RunEnd::Failed));
    }
}
