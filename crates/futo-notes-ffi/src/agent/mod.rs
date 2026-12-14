//! UniFFI projection of the chat agent: the runtime, the `ChatSession` object and its
//! exports, the free functions and the listener adapter.

mod contract;
#[cfg(any(debug_assertions, test))]
mod stand_in;

use std::sync::{Arc, LazyLock};

use futo_notes_agent as agent;
use futo_notes_store as store;

use crate::notes::project_mutation;
use crate::NoteMutation;

pub use contract::{
    ChatConfig, ChatConversationCost, ChatConversationSummary, ChatDiffKind, ChatDiffLine,
    ChatError, ChatEvent, ChatFailure, ChatFailureKind, ChatItem, ChatModelInfo, ChatModelScores,
    ChatModelSize, ChatModelSort, ChatOperation, ChatOperationKind, ChatPhase, ChatProposal,
    ChatProposalStatus, ChatRecoveredOperation, ChatRecoveredOutcome, ChatReplyEnd, ChatRunEnd,
    ChatSkippedNote, ChatUndoReport, ChatUsage,
};

/// The agent's own runtime: streaming stays off async-compat's single thread live sync uses.
static AGENT_RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("futo-agent")
        .enable_all()
        .build()
        .expect("agent runtime")
});

/// Callbacks run off the main thread. Never call back into ChatSession from inside one.
#[uniffi::export(callback_interface)]
pub trait ChatListener: Send + Sync {
    /// On an agent runtime thread: hop to the main thread, do not block.
    fn on_event(&self, event: ChatEvent);

    /// Called on a background thread before an approved proposal changes the vault, and
    /// again after each of its operations lands (the JSON then says how many had).
    /// Write `conversation_json` as conversation `conversation_id`'s file and return only once
    /// it is written: reopening it after a kill mid-apply finds what landed and keeps its undo.
    /// Throw when it was not written (or the conversation was deleted): before the first
    /// change, no note changes, a `Failed` event reports the reason, and the proposal waits
    /// for approval again; later, the apply stops there and reports it.
    /// Unlike `on_event`, this blocks the apply on purpose; do not hop to the main thread.
    /// It runs while the note store is locked: do not call into the note store.
    fn save_before_apply(
        &self,
        conversation_id: String,
        conversation_json: String,
    ) -> Result<(), ChatError>;
}

/// Converts each agent event for the shell; mutations are projected with `project_mutation`.
struct FfiChatListener {
    store: Arc<store::LocalNoteStore>,
    listener: Box<dyn ChatListener>,
}

impl FfiChatListener {
    fn project(&self, mutations: Vec<store::MutationResult>) -> Vec<NoteMutation> {
        mutations
            .into_iter()
            .map(|mutation| project_mutation(&self.store, mutation))
            .collect()
    }
}

impl agent::AgentListener for FfiChatListener {
    fn on_event(&self, event: agent::AgentEvent) {
        use agent::AgentEvent as A;
        let event = match event {
            A::ReplyText { delta } => ChatEvent::ReplyText { delta },
            A::ReasoningText { delta } => ChatEvent::ReasoningText { delta },
            A::ToolCallStarted {
                call_id,
                name,
                arguments,
            } => ChatEvent::ToolCallStarted {
                call_id,
                name,
                arguments,
            },
            A::ToolCallFinished { call_id, result } => {
                ChatEvent::ToolCallFinished { call_id, result }
            }
            A::ProposalAwaitingApproval { proposal } => ChatEvent::ProposalAwaitingApproval {
                proposal: proposal.into(),
            },
            A::ProposalApplied {
                proposal_id,
                mutations,
                applied,
                total,
                failure,
            } => ChatEvent::ProposalApplied {
                proposal_id,
                mutations: self.project(mutations),
                applied,
                total,
                failure,
            },
            A::Usage(usage) => ChatEvent::Usage {
                usage: usage.into(),
            },
            A::PausedAtCallLimit { calls } => ChatEvent::PausedAtCallLimit { calls },
            A::Error(failure) => ChatEvent::Failed {
                failure: failure.into(),
            },
            A::Finished { end } => ChatEvent::Finished { end: end.into() },
        };
        self.listener.on_event(event);
    }

    fn save_before_apply(
        &self,
        conversation_id: String,
        conversation_json: String,
    ) -> Result<(), String> {
        self.listener
            .save_before_apply(conversation_id, conversation_json)
            .map_err(|error| match error {
                ChatError::Store { reason } => reason,
                other => other.to_string(),
            })
    }
}

#[derive(uniffi::Object)]
pub struct ChatSession {
    inner: agent::AgentSession,
    store: Arc<store::LocalNoteStore>,
}

/// Called by `NoteStore::open_chat`, which keeps the store's `inner` private.
pub(crate) fn open_chat_session(
    store: &Arc<store::LocalNoteStore>,
    conversation_json: Option<String>,
    listener: Box<dyn ChatListener>,
) -> Result<Arc<ChatSession>, ChatError> {
    let conversation = match conversation_json {
        Some(json) => agent::Conversation::from_json(&json)?,
        None => agent::Conversation::new(now_ms()),
    };
    let listener = Arc::new(FfiChatListener {
        store: Arc::clone(store),
        listener,
    });
    let inner = agent::AgentSession::open(
        Arc::clone(store),
        conversation,
        listener,
        AGENT_RUNTIME.handle().clone(),
    );
    Ok(Arc::new(ChatSession {
        inner,
        store: Arc::clone(store),
    }))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

#[uniffi::export]
impl ChatSession {
    pub fn set_config(&self, config: ChatConfig) {
        self.inner.set_config(config.into());
    }

    pub fn send(&self, text: String) -> Result<(), ChatError> {
        Ok(self.inner.send(text)?)
    }

    pub fn approve(&self) -> Result<(), ChatError> {
        Ok(self.inner.approve()?)
    }

    pub fn reject(&self, reason: Option<String>) -> Result<(), ChatError> {
        Ok(self.inner.reject(reason)?)
    }

    pub fn resume(&self) -> Result<(), ChatError> {
        Ok(self.inner.resume()?)
    }

    pub fn stop(&self, interrupted: bool) {
        self.inner.stop(interrupted);
    }

    /// Blocking: call off the main thread.
    pub fn undo(&self, proposal_id: String) -> Result<ChatUndoReport, ChatError> {
        let report = self.inner.undo(&proposal_id)?;
        Ok(ChatUndoReport {
            proposal_id: report.proposal_id,
            mutations: report
                .mutations
                .into_iter()
                .map(|mutation| project_mutation(&self.store, mutation))
                .collect(),
            undone: report.undone,
            skipped: report.skipped.into_iter().map(Into::into).collect(),
        })
    }

    pub fn phase(&self) -> ChatPhase {
        self.inner.phase().into()
    }

    pub fn transcript(&self) -> Vec<ChatItem> {
        self.inner
            .transcript()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    pub fn export_conversation(&self) -> String {
        self.inner.export()
    }

    pub fn summary(&self) -> ChatConversationSummary {
        self.inner.summary().into()
    }

    pub fn context_tokens(&self) -> Option<u64> {
        self.inner.context_tokens()
    }

    /// Blocking: call off the main thread.
    pub fn resolve_link(&self, target: String) -> Option<String> {
        self.inner.resolve_link(&target)
    }
}

/// `models` in the picker's chosen order; see `futo_notes_agent::sort_models`.
#[uniffi::export]
pub fn chat_sort_models(models: Vec<ChatModelInfo>, sort: ChatModelSort) -> Vec<ChatModelInfo> {
    let mut models: Vec<agent::ModelInfo> = models.into_iter().map(Into::into).collect();
    agent::sort_models(&mut models, sort.into());
    models.into_iter().map(Into::into).collect()
}

/// The parameter counts already in the cache file at `cache_path`. Reads a file only.
#[uniffi::export]
pub fn chat_cached_model_sizes(cache_path: String) -> Vec<ChatModelSize> {
    agent::cached_model_sizes(std::path::Path::new(&cache_path))
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Looks up on Hugging Face the counts the cache does not have, saves them, and returns every
/// known count for `hugging_face_ids`. Never fails: a count that could not be had is left out.
/// Blocking (`AGENT_RUNTIME.block_on`): call from a background thread, never a runtime worker.
#[uniffi::export]
pub fn chat_fetch_model_sizes(
    hugging_face_ids: Vec<String>,
    cache_path: String,
) -> Vec<ChatModelSize> {
    let path = std::path::Path::new(&cache_path);
    let Ok(client) = agent::http_client() else {
        return chat_cached_model_sizes(cache_path);
    };
    AGENT_RUNTIME
        .block_on(agent::fetch_model_sizes(
            &client,
            agent::HUGGING_FACE_BASE_URL,
            &hugging_face_ids,
            path,
            now_ms() / 1000,
        ))
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Blocking (`AGENT_RUNTIME.block_on`): call from a background thread, never a runtime worker.
#[uniffi::export]
pub fn chat_models(today_iso: String) -> Result<Vec<ChatModelInfo>, ChatError> {
    let client = agent::http_client()?;
    let models = AGENT_RUNTIME.block_on(agent::fetch_models(
        &client,
        agent::DEFAULT_BASE_URL,
        &today_iso,
    ))?;
    Ok(models.into_iter().map(Into::into).collect())
}

/// A `[[...]]` link in a reply. `start`/`end` are UTF-16 offsets of the whole link (an
/// NSRange). `target` is what to resolve, exactly as written; `label` is what to show, as
/// literal text, never as Markdown.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatReplyLink {
    pub start: u32,
    pub end: u32,
    pub target: String,
    pub label: String,
}

/// The links in a reply's text, in order, by the note rule.
#[uniffi::export]
pub fn chat_reply_links(text: String) -> Vec<ChatReplyLink> {
    let utf16 = |byte: usize| text[..byte].encode_utf16().count() as u32;
    agent::reply_links(&text)
        .into_iter()
        .map(|link| ChatReplyLink {
            start: utf16(link.start),
            end: utf16(link.end),
            target: link.target,
            label: link.label,
        })
        .collect()
}

#[uniffi::export]
pub fn chat_default_system_prompt() -> String {
    agent::DEFAULT_SYSTEM_PROMPT.to_owned()
}

#[uniffi::export]
pub fn chat_conversation_summary(json: String) -> Result<ChatConversationSummary, ChatError> {
    Ok(agent::summarize(&json)?.into())
}
