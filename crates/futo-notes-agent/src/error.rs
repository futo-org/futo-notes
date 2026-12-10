#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentError {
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
    #[error("conversation file is not readable: {0}")]
    InvalidConversation(String),
    #[error("note store error: {0}")]
    Store(String),
}
