use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::openrouter::Message;
use crate::proposal::{Proposal, UndoRecord};
use crate::{AgentError, Phase, ProposalStatus, ReplyEnd, TranscriptItem};

pub const CONVERSATION_VERSION: u32 = 1;

/// The tool result for a call the user stopped before it finished.
pub(crate) const CANCELLED_RESULT: &str =
    r#"{"status":"cancelled","reason":"The user stopped the run before this tool finished."}"#;

const TITLE_CHARS: usize = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub(crate) version: u32,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) created_ms: i64,
    pub(crate) updated_ms: i64,
    pub(crate) model: Option<String>,
    pub(crate) history: Vec<Message>,
    pub(crate) transcript: Vec<TranscriptItem>,
    pub(crate) proposals: Vec<ProposalRecord>,
    pub(crate) pending: Option<PendingApproval>,
    pub(crate) notes_for_model: Vec<String>,
    pub(crate) seen: BTreeMap<String, String>,
    pub(crate) calls_this_run: u32,
    pub(crate) phase: Phase,
    pub(crate) last_context_tokens: Option<u64>,
    pub(crate) next_proposal: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProposalRecord {
    pub proposal: Proposal,
    pub status: ProposalStatus,
    pub call_id: String,
    pub undo: Option<UndoRecord>,
}

/// The tool results of the batch that holds the proposal, in call order. The proposal's own
/// slot is None until decided.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PendingApproval {
    pub proposal_id: String,
    pub call_ids: Vec<String>,
    pub results: Vec<Option<String>>,
}

impl Conversation {
    pub fn new(now_ms: i64) -> Self {
        Self {
            version: CONVERSATION_VERSION,
            id: now_ms.to_string(),
            title: "New chat".to_owned(),
            created_ms: now_ms,
            updated_ms: now_ms,
            model: None,
            history: Vec::new(),
            transcript: Vec::new(),
            proposals: Vec::new(),
            pending: None,
            notes_for_model: Vec::new(),
            seen: BTreeMap::new(),
            calls_this_run: 0,
            phase: Phase::Idle,
            last_context_tokens: None,
            next_proposal: 1,
        }
    }

    /// InvalidConversation if version != 1. A snapshot taken mid-run is repaired.
    pub fn from_json(json: &str) -> Result<Self, AgentError> {
        let value: serde_json::Value = serde_json::from_str(json).map_err(invalid)?;
        check_version(value.get("version").and_then(serde_json::Value::as_u64))?;
        let mut conversation: Self = serde_json::from_value(value).map_err(invalid)?;
        conversation.repair();
        Ok(conversation)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn summary(&self) -> ConversationSummary {
        ConversationSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            updated_ms: self.updated_ms,
        }
    }

    pub(crate) fn touch(&mut self) {
        self.updated_ms = now_ms();
    }

    /// Sets the title from the first user message; later messages leave it.
    pub(crate) fn title_from_first_message(&mut self, text: &str) {
        let first = !self
            .transcript
            .iter()
            .any(|item| matches!(item, TranscriptItem::User { .. }));
        let line = text.trim().lines().next().unwrap_or("").trim();
        if first && !line.is_empty() {
            self.title = line.chars().take(TITLE_CHARS).collect();
        }
    }

    /// Moves queued undo notices into the history as user messages.
    pub(crate) fn flush_notes(&mut self) {
        for content in self.notes_for_model.drain(..) {
            self.history.push(Message::User { content });
        }
    }

    /// Pushes one tool message per call, in order. Unfilled slots get the cancelled result.
    pub(crate) fn commit_batch(&mut self, call_ids: &[String], results: Vec<Option<String>>) {
        for (call_id, result) in call_ids.iter().zip(results) {
            self.history.push(Message::Tool {
                tool_call_id: call_id.clone(),
                content: result.unwrap_or_else(|| CANCELLED_RESULT.to_owned()),
            });
        }
    }

    /// Fills the transcript row of `call_id` if it has no result yet. True when filled.
    pub(crate) fn set_tool_result(&mut self, call_id: &str, text: &str) -> bool {
        for item in self.transcript.iter_mut().rev() {
            if let TranscriptItem::ToolCall {
                call_id: id,
                result,
                ..
            } = item
            {
                if id == call_id && result.is_none() {
                    *result = Some(text.to_owned());
                    return true;
                }
            }
        }
        false
    }

    /// Sets the status of a proposal in its record and its transcript card.
    pub(crate) fn set_proposal_status(&mut self, proposal_id: &str, status: ProposalStatus) {
        if let Some(record) = self.record_mut(proposal_id) {
            record.status = status.clone();
        }
        for item in self.transcript.iter_mut().rev() {
            if let TranscriptItem::Proposal {
                proposal,
                status: card,
            } = item
            {
                if proposal.id == proposal_id {
                    *card = status;
                    return;
                }
            }
        }
    }

    pub(crate) fn record_mut(&mut self, proposal_id: &str) -> Option<&mut ProposalRecord> {
        self.proposals
            .iter_mut()
            .find(|record| record.proposal.id == proposal_id)
    }

    /// Makes a snapshot taken in any phase resumable: Applying waits for approval again;
    /// Running ends with every open tool call answered as cancelled.
    pub(crate) fn repair(&mut self) {
        match self.phase {
            Phase::Applying | Phase::AwaitingApproval if self.pending.is_some() => {
                self.phase = Phase::AwaitingApproval;
            }
            Phase::Paused => {}
            _ => {
                self.phase = Phase::Idle;
                self.pending = None;
                self.answer_open_calls();
            }
        }
        for item in &mut self.transcript {
            if let TranscriptItem::Reply { end, .. } = item {
                if *end == ReplyEnd::Streaming {
                    *end = ReplyEnd::Interrupted;
                }
            }
        }
    }

    /// The stopped-cleanup repair for a batch that was never committed.
    fn answer_open_calls(&mut self) {
        let Some(at) = self
            .history
            .iter()
            .rposition(|message| matches!(message, Message::Assistant { .. }))
        else {
            return;
        };
        let Message::Assistant { tool_calls, .. } = &self.history[at] else {
            return;
        };
        let answered: Vec<&str> = self.history[at + 1..]
            .iter()
            .filter_map(|message| match message {
                Message::Tool { tool_call_id, .. } => Some(tool_call_id.as_str()),
                _ => None,
            })
            .collect();
        let open: Vec<String> = tool_calls
            .iter()
            .filter(|call| !answered.contains(&call.id.as_str()))
            .map(|call| call.id.clone())
            .collect();
        let slots = vec![None; open.len()];
        self.commit_batch(&open, slots);
        let dismissed: Vec<String> = self
            .proposals
            .iter()
            .filter(|record| record.status == ProposalStatus::Pending)
            .map(|record| record.proposal.id.clone())
            .collect();
        for id in dismissed {
            self.set_proposal_status(&id, ProposalStatus::Dismissed);
        }
        for item in &mut self.transcript {
            if let TranscriptItem::ToolCall {
                result: result @ None,
                ..
            } = item
            {
                *result = Some(CANCELLED_RESULT.to_owned());
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub updated_ms: i64,
}

pub fn summarize(json: &str) -> Result<ConversationSummary, AgentError> {
    #[derive(Deserialize)]
    struct Head {
        version: u64,
        id: String,
        title: String,
        updated_ms: i64,
    }
    let head: Head = serde_json::from_str(json).map_err(invalid)?;
    check_version(Some(head.version))?;
    Ok(ConversationSummary {
        id: head.id,
        title: head.title,
        updated_ms: head.updated_ms,
    })
}

fn check_version(version: Option<u64>) -> Result<(), AgentError> {
    if version == Some(u64::from(CONVERSATION_VERSION)) {
        return Ok(());
    }
    let found = version.map_or_else(|| "none".to_owned(), |v| v.to_string());
    Err(AgentError::InvalidConversation(format!(
        "unsupported version {found}"
    )))
}

fn invalid(error: serde_json::Error) -> AgentError {
    AgentError::InvalidConversation(error.to_string())
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}
