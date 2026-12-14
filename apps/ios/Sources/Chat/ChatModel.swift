import Foundation
import UIKit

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

/// The chat view model: the session, the rows and the phase.
@MainActor
final class ChatModel: ObservableObject {
    @Published private(set) var rows: [ChatRow] = []
    @Published private(set) var phase: ChatPhase = .idle
    @Published private(set) var working = false
    @Published var draft = ""
    @Published private(set) var lastContextTokens: UInt64?
    /// The sum of the replies' cost so far, from the core.
    @Published private(set) var cost: ChatConversationCost
    /// An inline message about the last action, such as "A note is still saving".
    @Published private(set) var banner: String?
    /// Proposal ids whose undo is running.
    @Published private(set) var undoing: Set<String> = []
    let session: ChatSession
    /// The id of this conversation, which is also its file name.
    let conversationId: String

    private let store: NotesStore
    private let funnel: ChatEventFunnel
    private var nextRowId = 0
    private var closed = false
    /// Set when the conversation was deleted, so a late event cannot save it back.
    private var discarded = false
    private var backgroundTask = UIBackgroundTaskIdentifier.invalid

    init(store: NotesStore, conversationJson: String?) {
        self.store = store
        let funnel = ChatEventFunnel()
        self.funnel = funnel
        // A saved file the core refuses (a newer version, a corrupt file) opens as a new chat.
        // Only the Rust store can refuse a fresh conversation, and it has no input to refuse.
        session =
            (try? store.vault.openChat(conversation: conversationJson, listener: funnel))
            ?? (try! store.vault.openChat(conversation: nil, listener: funnel))
        let summary = session.summary()
        conversationId = summary.id
        cost = summary.cost
        ChatConversationFiles.currentId = conversationId
        rows = session.transcript().map { row(for: $0) }
        phase = session.phase()
        // A snapshot cut off during a tool batch ends on a tool row: offer Retry as if interrupted.
        if phase == .idle, case .tool? = rows.last {
            rows.append(
                .reply(
                    ChatReplyRow(
                        id: makeId(), text: "", reasoning: "", usage: nil, end: .interrupted)))
        }
        lastContextTokens = session.contextTokens()
        // Opening may have settled an apply the app did not outlive: keep that verdict on disk.
        if conversationJson != nil { save() }
        let stream = funnel.stream
        // Strong on purpose: a closed model must still handle the late events of a run the core
        // cannot cancel (an apply), so its undo record is saved. close() ends the stream.
        Task {
            for await event in stream {
                self.handle(event)
            }
        }
    }

    // MARK: Actions

    func send() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, !working else { return }
        if phase == .awaitingApproval {
            banner = "Approve or reject the proposal first."
            return
        }
        banner = nil
        configure()
        do {
            try session.send(text: text)
        } catch {
            banner = chatErrorText(error)
            return
        }
        rows.append(.user(ChatUserRow(id: makeId(), text: text)))
        draft = ""
        working = true
        phase = .running
        save()
    }

    func stop() {
        session.stop(interrupted: false)
    }

    func approve() async {
        guard !working else { return }
        banner = nil
        working = true
        if !(await waitForEditorsToSettle()) {
            working = false
            banner = "A note is still saving. Try again in a moment."
            return
        }
        configure()
        do {
            try session.approve()
            phase = .applying
        } catch {
            working = false
            banner = chatErrorText(error)
        }
    }

    func reject(reason: String?) {
        guard !working else { return }
        banner = nil
        let trimmed = reason?.trimmingCharacters(in: .whitespacesAndNewlines)
        let given = (trimmed?.isEmpty ?? true) ? nil : trimmed
        configure()
        do {
            try session.reject(reason: given)
        } catch {
            banner = chatErrorText(error)
            return
        }
        updateProposal(status: .rejected(reason: given)) { $0 == .pending }
        working = true
        phase = .running
    }

    func resume() {
        guard !working else { return }
        banner = nil
        configure()
        do {
            try session.resume()
        } catch {
            banner = chatErrorText(error)
            return
        }
        working = true
        phase = .running
    }

    func undo(proposalId: String) async {
        guard !working, !undoing.contains(proposalId) else { return }
        banner = nil
        undoing.insert(proposalId)
        defer { undoing.remove(proposalId) }
        if !(await waitForEditorsToSettle()) {
            banner = "A note is still saving. Try again in a moment."
            return
        }
        let session = session
        do {
            let report = try await Task.detached { try session.undo(proposalId: proposalId) }.value
            store.applyAgentMutations(report.mutations)
            updateProposal(id: proposalId, status: .undone(skipped: report.skipped)) { _ in true }
            var text =
                "Undone: "
                + (report.undone.isEmpty ? "nothing" : report.undone.joined(separator: ", "))
            if !report.skipped.isEmpty {
                text += "; skipped: " + report.skipped.map(\.id).joined(separator: ", ")
                text += " (changed since)"
            }
            rows.append(.notice(ChatNoticeRow(id: makeId(), text: text)))
            save()
        } catch {
            banner = chatErrorText(error)
        }
    }

    func resolve(_ target: String) async -> String? {
        let session = session
        return await Task.detached { session.resolveLink(target: target) }.value
    }

    /// Stops the run and lets the event stream end once the run's last event is in.
    /// The state at the moment of closing is saved first, unless the conversation is deleted.
    func close(discarding: Bool = false) {
        discarded = discarding
        if discarding { funnel.discard() }
        closed = true
        session.stop(interrupted: false)
        save()
        endBackgroundTask()
        if !working { funnel.finish() }
    }

    // MARK: Saving and suspension

    /// Writes the conversation as the Rust core exports it. An empty chat has no file.
    func save() {
        guard !discarded, !rows.isEmpty else { return }
        ChatConversationFiles.write(json: session.exportConversation(), id: conversationId)
        // A closed model (undo or an apply finishing late) must not take "current" back.
        if !closed { ChatConversationFiles.currentId = conversationId }
    }

    /// The app went to the background: save, and ask for time to let a running reply finish.
    func appDidEnterBackground() {
        save()
        guard working, backgroundTask == .invalid else { return }
        backgroundTask = UIApplication.shared.beginBackgroundTask(withName: "chat-run") {
            [weak self] in
            MainActor.assumeIsolated { self?.backgroundTimeRanOut() }
        }
    }

    func appWillEnterForeground() {
        endBackgroundTask()
    }

    /// The system will suspend the app: end the run as Interrupted. The Interrupted row, with
    /// Retry, shows once the run's last event arrives; the saved snapshot reopens the same way.
    private func backgroundTimeRanOut() {
        // Only a run in flight is cut off; a pending proposal or a pause waits for the user.
        let phase = session.phase()
        if phase == .running || phase == .applying { session.stop(interrupted: true) }
        save()
        endBackgroundTask()
    }

    private func endBackgroundTask() {
        guard backgroundTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTask)
        backgroundTask = .invalid
    }

    // MARK: Events

    private func handle(_ event: ChatEvent) {
        switch event {
        case .replyText(let delta):
            appendToReply { $0.text += delta }
        case .reasoningText(let delta):
            appendToReply { $0.reasoning += delta }
        case .toolCallStarted(let callId, let name, let arguments):
            rows.append(
                .tool(
                    ChatToolRow(
                        id: makeId(), callId: callId, name: name, arguments: arguments,
                        result: nil)))
        case .toolCallFinished(let callId, let result):
            if let index = rows.lastIndex(where: { $0.toolCallId == callId }),
                case .tool(var tool) = rows[index]
            {
                tool.result = result
                rows[index] = .tool(tool)
            }
        case .proposalAwaitingApproval(let proposal):
            rows.append(
                .proposal(
                    ChatProposalRow(
                        id: "proposal-\(proposal.id)", proposal: proposal, status: .pending)))
            phase = .awaitingApproval
            working = false
            endBackgroundTask()
            save()
        case .proposalApplied(let proposalId, let mutations, let applied, let total, let failure):
            store.applyAgentMutations(mutations)
            updateProposal(
                id: proposalId, status: .applied(applied: applied, total: total, failure: failure)
            ) { _ in true }
            phase = .running
            save()
        case .usage(let usage):
            attach(usage)
            lastContextTokens = usage.promptTokens + usage.completionTokens
            cost = session.summary().cost
        case .pausedAtCallLimit(let calls):
            rows.append(.paused(ChatPausedRow(id: makeId(), calls: calls)))
            phase = .paused
            working = false
            endBackgroundTask()
            save()
        case .failed(let failure):
            rows.append(.failure(ChatFailureRow(id: makeId(), failure: failure)))
            working = false
            endBackgroundTask()
            save()
        case .finished(let end):
            finish(end)
        }
    }

    private func finish(_ end: ChatRunEnd) {
        working = false
        phase = .idle
        // A reply stopped before its usage arrived makes the total partial.
        cost = session.summary().cost
        endBackgroundTask()
        if let index = rows.lastIndex(where: { $0.isReply }), case .reply(var reply) = rows[index],
            reply.end == .streaming
        {
            switch end {
            case .completed: reply.end = .complete
            case .stopped: reply.end = .stopped
            case .interrupted: reply.end = .interrupted
            case .failed: reply.end = .failed
            }
            rows[index] = .reply(reply)
        } else if end == .interrupted {
            // Cut off between replies: an empty Interrupted reply carries the Retry.
            rows.append(
                .reply(
                    ChatReplyRow(
                        id: makeId(), text: "", reasoning: "", usage: nil, end: .interrupted)))
        }
        if end == .stopped || end == .interrupted {
            updateProposal(status: .dismissed) { $0 == .pending }
        }
        save()
        if closed { funnel.finish() }
    }

    private func appendToReply(_ change: (inout ChatReplyRow) -> Void) {
        if case .reply(var reply)? = rows.last, reply.end == .streaming {
            change(&reply)
            rows[rows.count - 1] = .reply(reply)
        } else {
            var reply = ChatReplyRow(
                id: makeId(), text: "", reasoning: "", usage: nil, end: .streaming)
            change(&reply)
            rows.append(.reply(reply))
        }
    }

    /// A reply's usage closes it; a turn that only called tools gets an empty reply to hold it.
    private func attach(_ usage: ChatUsage) {
        if case .reply(var reply)? = rows.last, reply.end == .streaming {
            reply.usage = usage
            reply.end = .complete
            rows[rows.count - 1] = .reply(reply)
        } else {
            rows.append(
                .reply(
                    ChatReplyRow(
                        id: makeId(), text: "", reasoning: "", usage: usage, end: .complete)))
        }
    }

    private func updateProposal(
        id: String? = nil, status: ChatProposalStatus, where matches: (ChatProposalStatus) -> Bool
    ) {
        for index in rows.indices {
            guard case .proposal(var row) = rows[index], matches(row.status) else { continue }
            if let id, row.proposal.id != id { continue }
            row.status = status
            rows[index] = .proposal(row)
        }
    }

    // MARK: Helpers

    private func makeId() -> String {
        nextRowId += 1
        return "r\(nextRowId)"
    }

    private func row(for item: ChatItem) -> ChatRow {
        switch item {
        case .user(let text):
            return .user(ChatUserRow(id: makeId(), text: text))
        case .reply(let text, let reasoning, let usage, let end):
            return .reply(
                ChatReplyRow(
                    id: makeId(), text: text, reasoning: reasoning, usage: usage, end: end))
        case .toolCall(let callId, let name, let arguments, let result):
            return .tool(
                ChatToolRow(
                    id: makeId(), callId: callId, name: name, arguments: arguments, result: result))
        case .proposal(let proposal, let status):
            return .proposal(
                ChatProposalRow(id: "proposal-\(proposal.id)", proposal: proposal, status: status))
        case .failure(let failure):
            return .failure(ChatFailureRow(id: makeId(), failure: failure))
        case .paused(let calls):
            return .paused(ChatPausedRow(id: makeId(), calls: calls))
        case .notice(let text):
            return .notice(ChatNoticeRow(id: makeId(), text: text))
        }
    }

    private func configure() {
        session.setConfig(
            config: ChatConfig(
                apiKey: ChatKeychain.key() ?? "", model: ChatSettings.model,
                systemPrompt: ChatSettings.systemPrompt, today: Self.todayText(),
                providerOnly: []))
    }

    private static func todayText() -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "EEEE, d MMMM yyyy (yyyy-MM-dd)"
        return formatter.string(from: Date())
    }

    /// Polls like `DuoPagesView.closeEditor`: a note's editor may still be saving after Back.
    private func waitForEditorsToSettle() async -> Bool {
        for _ in 0..<50 {
            if TextFirstLeaves.unsettled == 0 { return true }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return TextFirstLeaves.unsettled == 0
    }
}

extension ChatRow {
    fileprivate var toolCallId: String? {
        if case .tool(let row) = self { return row.callId }
        return nil
    }

    fileprivate var isReply: Bool {
        if case .reply = self { return true }
        return false
    }
}
