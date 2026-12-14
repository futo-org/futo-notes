//! The chat agent: one OpenRouter chat-completions loop over the local note
//! engine, with read tools, web search and page fetching, one approval-gated write tool,
//! apply and undo.
mod config;
mod conversation;
mod error;
mod event;
mod links;
pub mod openrouter;
mod prompt;
mod proposal;
mod run;
mod session;
mod tools;
mod web;

pub use config::{AgentConfig, CALL_LIMIT, DEFAULT_BASE_URL, DEFAULT_SEARXNG_URL};
pub use conversation::{summarize, Conversation, ConversationSummary, CONVERSATION_VERSION};
pub use error::AgentError;
pub use event::{
    AgentEvent, DiffKind, DiffLine, Failure, FailureKind, OperationKind, OperationView,
    ProposalStatus, ProposalView, RecoveredOperation, RecoveredOutcome, ReplyEnd, RunEnd,
    SkippedNote, TranscriptItem, UndoReport, Usage,
};
pub use links::{reply_links, ReplyLink};
pub use openrouter::http_client;
pub use openrouter::models::{fetch_models, ModelInfo};
pub use prompt::DEFAULT_SYSTEM_PROMPT;
pub use session::{AgentListener, AgentSession, Phase};
