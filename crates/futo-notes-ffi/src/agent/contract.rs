//! The chat records, enums and error that cross the boundary: field-for-field projections of
//! the agent crate's public types, with a `Chat` prefix.

use futo_notes_agent as agent;

use crate::NoteMutation;

#[derive(Clone, PartialEq, uniffi::Record)]
pub struct ChatConfig {
    pub api_key: String,
    pub model: String,
    pub system_prompt: Option<String>,
    pub today: String,
}

/// The key is never printed.
impl std::fmt::Debug for ChatConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatConfig")
            .field("api_key", &"[key]")
            .field("model", &self.model)
            .field("system_prompt", &self.system_prompt)
            .field("today", &self.today)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatPhase {
    Idle,
    Running,
    AwaitingApproval,
    Applying,
    Paused,
}

#[derive(uniffi::Enum)]
pub enum ChatEvent {
    ReplyText {
        delta: String,
    },
    ReasoningText {
        delta: String,
    },
    ToolCallStarted {
        call_id: String,
        name: String,
        arguments: String,
    },
    ToolCallFinished {
        call_id: String,
        result: String,
    },
    ProposalAwaitingApproval {
        proposal: ChatProposal,
    },
    ProposalApplied {
        proposal_id: String,
        mutations: Vec<NoteMutation>,
        applied: u32,
        total: u32,
        failure: Option<String>,
    },
    Usage {
        usage: ChatUsage,
    },
    PausedAtCallLimit {
        calls: u32,
    },
    /// The plan's "error" event, named so it does not clash with Swift's `Error`.
    Failed {
        failure: ChatFailure,
    },
    Finished {
        end: ChatRunEnd,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatUsage {
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub reasoning_tokens: u64,
    pub cost: Option<f64>,
    pub elapsed_ms: u64,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatFailure {
    pub kind: ChatFailureKind,
    pub status: Option<u16>,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatFailureKind {
    Auth,
    Credits,
    RoutingRefused,
    ContextFull,
    RateLimited,
    Provider,
    Network,
    Protocol,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatRunEnd {
    Completed,
    Stopped,
    Interrupted,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatReplyEnd {
    Streaming,
    Complete,
    Stopped,
    Interrupted,
    Failed,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatProposal {
    pub id: String,
    pub summary: String,
    pub operations: Vec<ChatOperation>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatOperation {
    pub kind: ChatOperationKind,
    pub id: String,
    pub title: String,
    pub folder: String,
    pub new_title: Option<String>,
    pub new_folder: Option<String>,
    pub content: Option<String>,
    pub diff: Vec<ChatDiffLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatOperationKind {
    Create,
    Edit,
    Delete,
    Rename,
    Move,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatDiffLine {
    pub kind: ChatDiffKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatDiffKind {
    Context,
    Added,
    Removed,
    Gap,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ChatItem {
    User {
        text: String,
    },
    Reply {
        text: String,
        reasoning: String,
        usage: Option<ChatUsage>,
        end: ChatReplyEnd,
    },
    ToolCall {
        call_id: String,
        name: String,
        arguments: String,
        result: Option<String>,
    },
    Proposal {
        proposal: ChatProposal,
        status: ChatProposalStatus,
    },
    Failure {
        failure: ChatFailure,
    },
    Paused {
        calls: u32,
    },
    Notice {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ChatProposalStatus {
    Pending,
    Applied {
        applied: u32,
        total: u32,
        failure: Option<String>,
    },
    Rejected {
        reason: Option<String>,
    },
    Dismissed,
    Undone {
        skipped: Vec<ChatSkippedNote>,
    },
    /// Applying was cut off by a crash: each operation's outcome, in proposal order. No Undo.
    Recovered {
        operations: Vec<ChatRecoveredOperation>,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatRecoveredOperation {
    pub op: String,
    pub id: String,
    pub outcome: ChatRecoveredOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatRecoveredOutcome {
    Applied,
    NotApplied,
    Uncertain,
}

#[derive(uniffi::Record)]
pub struct ChatUndoReport {
    pub proposal_id: String,
    pub mutations: Vec<NoteMutation>,
    pub undone: Vec<String>,
    pub skipped: Vec<ChatSkippedNote>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatSkippedNote {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatModelInfo {
    pub id: String,
    pub name: String,
    pub created: i64,
    pub context_length: u64,
    pub prompt_usd_per_mtok: Option<f64>,
    pub completion_usd_per_mtok: Option<f64>,
    pub expiration_date: Option<String>,
    pub endpoint_tags: Vec<String>,
    pub hugging_face_id: Option<String>,
    pub scores: ChatModelScores,
}

/// Artificial Analysis indexes; None where OpenRouter has no score.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatModelScores {
    pub intelligence: Option<f64>,
    pub agentic: Option<f64>,
    pub multilingual: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatModelSort {
    Intelligence,
    Agentic,
    Multilingual,
    Newest,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatModelSize {
    pub hugging_face_id: String,
    pub parameters: u64,
    /// "27.8B", "1.2T".
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChatConversationSummary {
    pub id: String,
    pub title: String,
    pub updated_ms: i64,
    pub cost: ChatConversationCost,
}

/// The sum of the replies' usage cost. `unpriced_replies` > 0 makes `usd` a lower bound.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct ChatConversationCost {
    pub usd: f64,
    pub priced_replies: u32,
    pub unpriced_replies: u32,
}

/// No field is named `message`: it breaks the Kotlin compile.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error, thiserror::Error)]
pub enum ChatError {
    #[error("a run is in progress")]
    Busy,
    #[error("no key or model is set")]
    NotConfigured,
    #[error("no proposal is waiting for approval")]
    NotAwaitingApproval,
    #[error("there is nothing to continue")]
    NotResumable,
    #[error("no such proposal")]
    UnknownProposal,
    #[error("this proposal cannot be undone (not applied, or already undone)")]
    NotUndoable,
    #[error("conversation file is not readable: {reason}")]
    InvalidConversation { reason: String },
    #[error("note store error: {reason}")]
    Store { reason: String },
    #[error("{reason}")]
    Network { reason: String },
}

impl From<agent::AgentError> for ChatError {
    fn from(error: agent::AgentError) -> Self {
        match error {
            agent::AgentError::Busy => Self::Busy,
            agent::AgentError::NotConfigured => Self::NotConfigured,
            agent::AgentError::NotAwaitingApproval => Self::NotAwaitingApproval,
            agent::AgentError::NotResumable => Self::NotResumable,
            agent::AgentError::UnknownProposal => Self::UnknownProposal,
            agent::AgentError::NotUndoable => Self::NotUndoable,
            agent::AgentError::InvalidConversation(reason) => Self::InvalidConversation { reason },
            agent::AgentError::Store(reason) => Self::Store { reason },
        }
    }
}

impl From<ChatConfig> for agent::AgentConfig {
    fn from(config: ChatConfig) -> Self {
        let mut out = Self::new(config.api_key, config.model, config.today);
        out.system_prompt = config.system_prompt;
        // Debug builds only: point a simulator run at a local stand-in; never read in release.
        #[cfg(debug_assertions)]
        super::stand_in::stand_in(&mut out, std::env::var("FUTO_CHAT_BASE_URL").ok());
        out
    }
}

impl From<agent::Phase> for ChatPhase {
    fn from(phase: agent::Phase) -> Self {
        match phase {
            agent::Phase::Idle => Self::Idle,
            agent::Phase::Running => Self::Running,
            agent::Phase::AwaitingApproval => Self::AwaitingApproval,
            agent::Phase::Applying => Self::Applying,
            agent::Phase::Paused => Self::Paused,
        }
    }
}

impl From<agent::Usage> for ChatUsage {
    fn from(usage: agent::Usage) -> Self {
        Self {
            model: usage.model,
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
            reasoning_tokens: usage.reasoning_tokens,
            cost: usage.cost,
            elapsed_ms: usage.elapsed_ms,
            finish_reason: usage.finish_reason,
        }
    }
}

impl From<agent::FailureKind> for ChatFailureKind {
    fn from(kind: agent::FailureKind) -> Self {
        match kind {
            agent::FailureKind::Auth => Self::Auth,
            agent::FailureKind::Credits => Self::Credits,
            agent::FailureKind::RoutingRefused => Self::RoutingRefused,
            agent::FailureKind::ContextFull => Self::ContextFull,
            agent::FailureKind::RateLimited => Self::RateLimited,
            agent::FailureKind::Provider => Self::Provider,
            agent::FailureKind::Network => Self::Network,
            agent::FailureKind::Protocol => Self::Protocol,
            agent::FailureKind::Other => Self::Other,
        }
    }
}

impl From<agent::Failure> for ChatFailure {
    fn from(failure: agent::Failure) -> Self {
        Self {
            kind: failure.kind.into(),
            status: failure.status,
            detail: failure.detail,
        }
    }
}

impl From<agent::Failure> for ChatError {
    fn from(failure: agent::Failure) -> Self {
        Self::Network {
            reason: failure.detail,
        }
    }
}

impl From<agent::RunEnd> for ChatRunEnd {
    fn from(end: agent::RunEnd) -> Self {
        match end {
            agent::RunEnd::Completed => Self::Completed,
            agent::RunEnd::Stopped => Self::Stopped,
            agent::RunEnd::Interrupted => Self::Interrupted,
            agent::RunEnd::Failed => Self::Failed,
        }
    }
}

impl From<agent::ReplyEnd> for ChatReplyEnd {
    fn from(end: agent::ReplyEnd) -> Self {
        match end {
            agent::ReplyEnd::Streaming => Self::Streaming,
            agent::ReplyEnd::Complete => Self::Complete,
            agent::ReplyEnd::Stopped => Self::Stopped,
            agent::ReplyEnd::Interrupted => Self::Interrupted,
            agent::ReplyEnd::Failed => Self::Failed,
        }
    }
}

impl From<agent::OperationKind> for ChatOperationKind {
    fn from(kind: agent::OperationKind) -> Self {
        match kind {
            agent::OperationKind::Create => Self::Create,
            agent::OperationKind::Edit => Self::Edit,
            agent::OperationKind::Delete => Self::Delete,
            agent::OperationKind::Rename => Self::Rename,
            agent::OperationKind::Move => Self::Move,
        }
    }
}

impl From<agent::DiffKind> for ChatDiffKind {
    fn from(kind: agent::DiffKind) -> Self {
        match kind {
            agent::DiffKind::Context => Self::Context,
            agent::DiffKind::Added => Self::Added,
            agent::DiffKind::Removed => Self::Removed,
            agent::DiffKind::Gap => Self::Gap,
        }
    }
}

impl From<agent::DiffLine> for ChatDiffLine {
    fn from(line: agent::DiffLine) -> Self {
        Self {
            kind: line.kind.into(),
            text: line.text,
        }
    }
}

impl From<agent::OperationView> for ChatOperation {
    fn from(operation: agent::OperationView) -> Self {
        Self {
            kind: operation.kind.into(),
            id: operation.id,
            title: operation.title,
            folder: operation.folder,
            new_title: operation.new_title,
            new_folder: operation.new_folder,
            content: operation.content,
            diff: operation.diff.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<agent::ProposalView> for ChatProposal {
    fn from(proposal: agent::ProposalView) -> Self {
        Self {
            id: proposal.id,
            summary: proposal.summary,
            operations: proposal.operations.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<agent::SkippedNote> for ChatSkippedNote {
    fn from(note: agent::SkippedNote) -> Self {
        Self {
            id: note.id,
            reason: note.reason,
        }
    }
}

impl From<agent::ProposalStatus> for ChatProposalStatus {
    fn from(status: agent::ProposalStatus) -> Self {
        match status {
            agent::ProposalStatus::Pending => Self::Pending,
            agent::ProposalStatus::Applied {
                applied,
                total,
                failure,
            } => Self::Applied {
                applied,
                total,
                failure,
            },
            agent::ProposalStatus::Rejected { reason } => Self::Rejected { reason },
            agent::ProposalStatus::Dismissed => Self::Dismissed,
            agent::ProposalStatus::Undone { skipped } => Self::Undone {
                skipped: skipped.into_iter().map(Into::into).collect(),
            },
            agent::ProposalStatus::Recovered { operations } => Self::Recovered {
                operations: operations
                    .into_iter()
                    .map(|operation| ChatRecoveredOperation {
                        op: operation.op,
                        id: operation.id,
                        outcome: match operation.outcome {
                            agent::RecoveredOutcome::Applied => ChatRecoveredOutcome::Applied,
                            agent::RecoveredOutcome::NotApplied => ChatRecoveredOutcome::NotApplied,
                            agent::RecoveredOutcome::Uncertain => ChatRecoveredOutcome::Uncertain,
                        },
                    })
                    .collect(),
            },
        }
    }
}

impl From<agent::TranscriptItem> for ChatItem {
    fn from(item: agent::TranscriptItem) -> Self {
        match item {
            agent::TranscriptItem::User { text } => Self::User { text },
            agent::TranscriptItem::Reply {
                text,
                reasoning,
                usage,
                end,
            } => Self::Reply {
                text,
                reasoning,
                usage: usage.map(Into::into),
                end: end.into(),
            },
            agent::TranscriptItem::ToolCall {
                call_id,
                name,
                arguments,
                result,
            } => Self::ToolCall {
                call_id,
                name,
                arguments,
                result,
            },
            agent::TranscriptItem::Proposal { proposal, status } => Self::Proposal {
                proposal: proposal.into(),
                status: status.into(),
            },
            agent::TranscriptItem::Failure(failure) => Self::Failure {
                failure: failure.into(),
            },
            agent::TranscriptItem::Paused { calls } => Self::Paused { calls },
            agent::TranscriptItem::Notice { text } => Self::Notice { text },
        }
    }
}

impl From<agent::ModelInfo> for ChatModelInfo {
    fn from(model: agent::ModelInfo) -> Self {
        Self {
            id: model.id,
            name: model.name,
            created: model.created,
            context_length: model.context_length,
            prompt_usd_per_mtok: model.prompt_usd_per_mtok,
            completion_usd_per_mtok: model.completion_usd_per_mtok,
            expiration_date: model.expiration_date,
            endpoint_tags: model.endpoint_tags,
            hugging_face_id: model.hugging_face_id,
            scores: ChatModelScores {
                intelligence: model.scores.intelligence,
                agentic: model.scores.agentic,
                multilingual: model.scores.multilingual,
            },
        }
    }
}

impl From<ChatModelInfo> for agent::ModelInfo {
    fn from(model: ChatModelInfo) -> Self {
        Self {
            id: model.id,
            name: model.name,
            created: model.created,
            context_length: model.context_length,
            prompt_usd_per_mtok: model.prompt_usd_per_mtok,
            completion_usd_per_mtok: model.completion_usd_per_mtok,
            expiration_date: model.expiration_date,
            endpoint_tags: model.endpoint_tags,
            hugging_face_id: model.hugging_face_id,
            scores: agent::ModelScores {
                intelligence: model.scores.intelligence,
                agentic: model.scores.agentic,
                multilingual: model.scores.multilingual,
            },
        }
    }
}

impl From<ChatModelSort> for agent::ModelSort {
    fn from(sort: ChatModelSort) -> Self {
        match sort {
            ChatModelSort::Intelligence => Self::Intelligence,
            ChatModelSort::Agentic => Self::Agentic,
            ChatModelSort::Multilingual => Self::Multilingual,
            ChatModelSort::Newest => Self::Newest,
        }
    }
}

impl From<agent::ModelSize> for ChatModelSize {
    fn from(size: agent::ModelSize) -> Self {
        Self {
            hugging_face_id: size.hugging_face_id,
            parameters: size.parameters,
            label: size.label,
        }
    }
}

impl From<agent::ConversationSummary> for ChatConversationSummary {
    fn from(summary: agent::ConversationSummary) -> Self {
        Self {
            id: summary.id,
            title: summary.title,
            updated_ms: summary.updated_ms,
            cost: ChatConversationCost {
                usd: summary.cost.usd,
                priced_replies: summary.cost.priced_replies,
                unpriced_replies: summary.cost.unpriced_replies,
            },
        }
    }
}
