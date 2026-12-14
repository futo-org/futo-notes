use futo_notes_store::MutationResult;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AgentEvent {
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
        proposal: ProposalView,
    },
    ProposalApplied {
        proposal_id: String,
        mutations: Vec<MutationResult>,
        applied: u32,
        total: u32,
        failure: Option<String>,
    },
    Usage(Usage),
    PausedAtCallLimit {
        calls: u32,
    },
    Error(Failure),
    Finished {
        end: RunEnd,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RunEnd {
    Completed,
    Stopped,
    Interrupted,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// The model the chunk reports, else the requested id.
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub reasoning_tokens: u64,
    /// USD (usage.cost), None when absent.
    pub cost: Option<f64>,
    /// Request sent -> stream end, measured locally.
    pub elapsed_ms: u64,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    pub kind: FailureKind,
    pub status: Option<u16>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FailureKind {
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ReplyEnd {
    Streaming,
    Complete,
    Stopped,
    Interrupted,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TranscriptItem {
    User {
        text: String,
    },
    Reply {
        text: String,
        reasoning: String,
        usage: Option<Usage>,
        end: ReplyEnd,
    },
    ToolCall {
        call_id: String,
        name: String,
        arguments: String,
        result: Option<String>,
    },
    Proposal {
        proposal: ProposalView,
        status: ProposalStatus,
    },
    Failure(Failure),
    Paused {
        calls: u32,
    },
    Notice {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ProposalStatus {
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
        skipped: Vec<SkippedNote>,
    },
    /// Applying was cut off (the app was killed or crashed): what is known of each
    /// operation, in proposal order. Offers no Undo: after a crash nothing proves a note
    /// still holds only the agent's change.
    Recovered {
        operations: Vec<RecoveredOperation>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecoveredOperation {
    /// The operation's name: create, edit, delete, rename or move.
    pub op: String,
    /// The note it targets (a rename's or move's source).
    pub id: String,
    pub outcome: RecoveredOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecoveredOutcome {
    Applied,
    NotApplied,
    /// It may have landed; nobody can tell.
    Uncertain,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposalView {
    pub id: String,
    pub summary: String,
    pub operations: Vec<OperationView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationView {
    pub kind: OperationKind,
    /// Existing note id (Edit/Delete/Rename/Move) or new id (Create).
    pub id: String,
    pub title: String,
    pub folder: String,
    /// Rename.
    pub new_title: Option<String>,
    /// Move.
    pub new_folder: Option<String>,
    /// Create: the new note's text. Delete: the text being deleted.
    pub content: Option<String>,
    /// Edit only.
    pub diff: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OperationKind {
    Create,
    Edit,
    Delete,
    Rename,
    Move,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DiffKind {
    Context,
    Added,
    Removed,
    Gap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UndoReport {
    pub proposal_id: String,
    pub mutations: Vec<MutationResult>,
    /// Titles.
    pub undone: Vec<String>,
    pub skipped: Vec<SkippedNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkippedNote {
    pub id: String,
    pub reason: String,
}
