use std::collections::{BTreeMap, BTreeSet};

use futo_notes_store::LocalNoteStore;
use serde::{Deserialize, Serialize};

use crate::openrouter::Message;
use crate::proposal::{self, Proposal, UndoRecord};
use crate::tools::SeenTexts;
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
    pub(crate) seen: SeenTexts,
    pub(crate) calls_this_run: u32,
    pub(crate) phase: Phase,
    pub(crate) last_context_tokens: Option<u64>,
    pub(crate) next_proposal: u32,
    /// The URLs fetch_page may open: those in user messages, delivered read_note parts,
    /// web search citations and links on fetched pages, normalized (`web::normalize`).
    /// Absent in older files, and then rebuilt on load (`rebuild_seen_urls`).
    #[serde(default)]
    pub(crate) seen_urls: BTreeSet<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ProposalRecord {
    pub proposal: Proposal,
    pub status: ProposalStatus,
    pub call_id: String,
    pub undo: Option<UndoRecord>,
    /// Only in a snapshot saved while this proposal applied: how many operations, in apply
    /// order, had landed when it was saved. None in a file saved without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<u32>,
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
            seen_urls: BTreeSet::new(),
        }
    }

    /// InvalidConversation if version != 1. A snapshot taken mid-run is repaired when a
    /// session opens it, which first settles an interrupted apply against the vault.
    pub fn from_json(json: &str) -> Result<Self, AgentError> {
        let value: serde_json::Value = serde_json::from_str(json).map_err(invalid)?;
        check_version(value.get("version").and_then(serde_json::Value::as_u64))?;
        let rebuild = value.get("seen_urls").is_none();
        let mut conversation: Self = serde_json::from_value(value).map_err(invalid)?;
        if rebuild {
            conversation.rebuild_seen_urls();
        }
        Ok(conversation)
    }

    /// For a file saved before `seen_urls` existed (and so before fetch_page and web
    /// search): the URLs in its user messages and in the read_note parts it delivered,
    /// by the same rules as a live run.
    fn rebuild_seen_urls(&mut self) {
        for item in &self.transcript {
            let text = match item {
                TranscriptItem::User { text } => text.clone(),
                TranscriptItem::ToolCall {
                    name,
                    result: Some(result),
                    ..
                } if name == crate::tools::READ => {
                    let Ok(read) = serde_json::from_str::<serde_json::Value>(result) else {
                        continue;
                    };
                    // A delivered part has the note's id and text; an error has neither.
                    match (read.get("id"), read.get("text").and_then(|t| t.as_str())) {
                        (Some(_), Some(part)) => part.to_owned(),
                        _ => continue,
                    }
                }
                _ => continue,
            };
            self.seen_urls.extend(crate::web::urls_in(&text));
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn summary(&self) -> ConversationSummary {
        ConversationSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            updated_ms: self.updated_ms,
            cost: conversation_cost(&self.transcript),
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

    /// Decides the pending proposal: fills its slot with `result`, sets `status` and commits
    /// the batch. Returns the proposal's call id, None when nothing is pending.
    pub(crate) fn decide(&mut self, status: ProposalStatus, result: &str) -> Option<String> {
        let mut pending = self.pending.take()?;
        let call_id = self
            .record_mut(&pending.proposal_id)
            .map(|record| record.call_id.clone())
            .unwrap_or_default();
        if let Some(at) = pending.call_ids.iter().position(|id| *id == call_id) {
            pending.results[at] = Some(result.to_owned());
        }
        self.set_proposal_status(&pending.proposal_id, status);
        self.set_tool_result(&call_id, result);
        self.commit_batch(&pending.call_ids, pending.results);
        Some(call_id)
    }

    /// A snapshot saved while a proposal was applying (the app was killed or crashed
    /// mid-apply): the saved count says what landed. The card reports each operation, with
    /// no Undo, and the run ends, even when nothing landed: once applying began the proposal
    /// never waits for approval again. Blocking (reads the proposal's notes).
    pub(crate) fn recover_apply(&mut self, store: &LocalNoteStore) {
        if self.phase != Phase::Applying {
            return;
        }
        let Some(id) = self.pending.as_ref().map(|p| p.proposal_id.clone()) else {
            return;
        };
        let Some(record) = self.record_mut(&id) else {
            return;
        };
        let landed = record.landed.take();
        let found = proposal::recover(store, &record.proposal, landed);
        record.undo = None;
        // What the agent read of these notes may be stale now: it reads them again.
        for id in &found.touched {
            self.seen.remove(id);
        }
        let status = ProposalStatus::Recovered {
            operations: found.operations,
        };
        self.decide(status, &found.tool_result);
        self.transcript
            .push(TranscriptItem::Notice { text: found.notice });
        self.mark_interrupted();
        self.phase = Phase::Idle;
        self.touch();
    }

    /// The transcript ends on an Interrupted reply, which carries Retry: an empty one is
    /// added when the run was cut off between replies.
    pub(crate) fn mark_interrupted(&mut self) {
        if !matches!(
            self.transcript.last(),
            Some(TranscriptItem::Reply {
                end: ReplyEnd::Interrupted,
                ..
            })
        ) {
            self.transcript.push(TranscriptItem::Reply {
                text: String::new(),
                reasoning: String::new(),
                usage: None,
                end: ReplyEnd::Interrupted,
            });
        }
    }

    pub(crate) fn record_mut(&mut self, proposal_id: &str) -> Option<&mut ProposalRecord> {
        self.proposals
            .iter_mut()
            .find(|record| record.proposal.id == proposal_id)
    }

    /// Makes a snapshot taken in any phase resumable: Applying (left only when
    /// `recover_apply` found no record for the pending proposal) waits for approval again;
    /// Running ends with every open tool call answered as cancelled.
    pub(crate) fn repair(&mut self) {
        for item in &mut self.transcript {
            if let TranscriptItem::Reply { end, .. } = item {
                if *end == ReplyEnd::Streaming {
                    *end = ReplyEnd::Interrupted;
                }
            }
        }
        match self.phase {
            Phase::Applying | Phase::AwaitingApproval if self.pending.is_some() => {
                self.phase = Phase::AwaitingApproval;
            }
            Phase::Paused => {}
            phase => {
                // Saved mid-run, or (an older file) idle after a run cut off in a tool batch.
                let cut_off = phase == Phase::Running
                    || matches!(
                        self.transcript.last(),
                        Some(TranscriptItem::ToolCall { .. })
                    );
                self.phase = Phase::Idle;
                self.pending = None;
                self.answer_open_calls();
                if cut_off {
                    self.mark_interrupted();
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
    pub cost: ConversationCost,
}

/// What the conversation's replies cost, summed from the usage saved on each reply, so a file
/// saved before this existed has a total too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationCost {
    /// USD, the sum over the priced replies.
    pub usd: f64,
    /// Replies whose usage carried a cost.
    pub priced_replies: u32,
    /// Replies that produced output but have no cost: usage without `cost`, or a reply that
    /// was stopped or cut off before its usage arrived. Any makes `usd` a lower bound.
    pub unpriced_replies: u32,
}

/// Sums every finished reply. A reply still streaming is left out; one that ended with no
/// usage and no output (a request refused before it started) is assumed free.
pub fn conversation_cost(transcript: &[TranscriptItem]) -> ConversationCost {
    let mut total = ConversationCost::default();
    for item in transcript {
        let TranscriptItem::Reply {
            text,
            reasoning,
            usage,
            end,
        } = item
        else {
            continue;
        };
        if *end == ReplyEnd::Streaming {
            continue;
        }
        match usage.as_ref().map(|usage| usage.cost) {
            Some(Some(cost)) => {
                total.usd += cost;
                total.priced_replies += 1;
            }
            Some(None) => total.unpriced_replies += 1,
            None if !text.is_empty() || !reasoning.is_empty() => total.unpriced_replies += 1,
            None => {}
        }
    }
    total
}

pub fn summarize(json: &str) -> Result<ConversationSummary, AgentError> {
    #[derive(Deserialize)]
    struct Head {
        version: u64,
        id: String,
        title: String,
        updated_ms: i64,
        #[serde(default)]
        transcript: Vec<TranscriptItem>,
    }
    let head: Head = serde_json::from_str(json).map_err(invalid)?;
    check_version(Some(head.version))?;
    Ok(ConversationSummary {
        id: head.id,
        title: head.title,
        updated_ms: head.updated_ms,
        cost: conversation_cost(&head.transcript),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Usage;

    fn reply(text: &str, cost: Option<Option<f64>>, end: ReplyEnd) -> TranscriptItem {
        TranscriptItem::Reply {
            text: text.to_owned(),
            reasoning: String::new(),
            usage: cost.map(|cost| Usage {
                model: "m".to_owned(),
                prompt_tokens: 1,
                completion_tokens: 1,
                reasoning_tokens: 0,
                cost,
                elapsed_ms: 1,
                finish_reason: None,
            }),
            end,
        }
    }

    #[test]
    fn sums_every_priced_reply() {
        let transcript = vec![
            TranscriptItem::User {
                text: "hi".to_owned(),
            },
            reply("", Some(Some(0.25)), ReplyEnd::Complete),
            reply("done", Some(Some(0.5)), ReplyEnd::Complete),
        ];
        assert_eq!(
            conversation_cost(&transcript),
            ConversationCost {
                usd: 0.75,
                priced_replies: 2,
                unpriced_replies: 0,
            }
        );
    }

    #[test]
    fn counts_replies_without_a_cost_as_unpriced() {
        let transcript = vec![
            reply("a", Some(Some(0.5)), ReplyEnd::Complete),
            reply("b", Some(None), ReplyEnd::Complete),
            reply("cut off", None, ReplyEnd::Stopped),
            reply("", None, ReplyEnd::Failed),
            reply("still going", None, ReplyEnd::Streaming),
        ];
        assert_eq!(
            conversation_cost(&transcript),
            ConversationCost {
                usd: 0.5,
                priced_replies: 1,
                unpriced_replies: 2,
            }
        );
    }

    #[test]
    fn a_saved_file_summarizes_its_cost_and_an_empty_one_costs_nothing() {
        let mut conversation = Conversation::new(1);
        assert_eq!(
            summarize(&conversation.to_json()).unwrap().cost,
            ConversationCost::default()
        );
        conversation
            .transcript
            .push(reply("a", Some(Some(0.125)), ReplyEnd::Complete));
        let summary = summarize(&conversation.to_json()).unwrap();
        assert_eq!(summary.cost.usd, 0.125);
        assert_eq!(summary, conversation.summary());
    }

    #[test]
    fn a_head_without_a_transcript_still_summarizes() {
        let json = r#"{"version":1,"id":"7","title":"t","updated_ms":7}"#;
        assert_eq!(summarize(json).unwrap().cost, ConversationCost::default());
    }
}
