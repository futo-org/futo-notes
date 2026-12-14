import Foundation

struct ChatUserRow: Equatable {
    let id: String
    var text: String
}

struct ChatReplyRow: Equatable {
    let id: String
    var text: String
    var reasoning: String
    var usage: ChatUsage?
    var end: ChatReplyEnd
}

struct ChatToolRow: Equatable {
    let id: String
    let callId: String
    let name: String
    let arguments: String
    var result: String?
}

struct ChatProposalRow: Equatable {
    let id: String
    let proposal: ChatProposal
    var status: ChatProposalStatus
}

struct ChatFailureRow: Equatable {
    let id: String
    let failure: ChatFailure
}

struct ChatPausedRow: Equatable {
    let id: String
    let calls: UInt32
}

struct ChatNoticeRow: Equatable {
    let id: String
    let text: String
}

enum ChatRow: Equatable, Identifiable {
    case user(ChatUserRow)
    case reply(ChatReplyRow)
    case tool(ChatToolRow)
    case proposal(ChatProposalRow)
    case failure(ChatFailureRow)
    case paused(ChatPausedRow)
    case notice(ChatNoticeRow)

    var id: String {
        switch self {
        case .user(let row): return row.id
        case .reply(let row): return row.id
        case .tool(let row): return row.id
        case .proposal(let row): return row.id
        case .failure(let row): return row.id
        case .paused(let row): return row.id
        case .notice(let row): return row.id
        }
    }
}

/// The text to show for a chat error from the Rust side.
func chatErrorText(_ error: Error) -> String {
    guard let chatError = error as? ChatError else { return "\(error)" }
    switch chatError {
    case .InvalidConversation(let reason), .Store(let reason), .Network(let reason):
        return reason
    case .Busy: return "A run is still going."
    case .NotConfigured: return "Choose a model and add your OpenRouter key first."
    case .NotAwaitingApproval: return "No proposal is waiting for approval."
    case .NotResumable: return "There is nothing to continue."
    case .UnknownProposal: return "That proposal is not in this chat."
    case .NotUndoable: return "That proposal cannot be undone."
    }
}
