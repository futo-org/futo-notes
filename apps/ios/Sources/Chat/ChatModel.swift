import Foundation
import UIKit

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
    /// Full reset is under way: no apply, undo or run is admitted.
    private var retired = false
    /// A run is going in the core: its last event (a proposal, the call-limit pause or
    /// Finished) has not been handled yet.
    private(set) var runInFlight = false
    /// The reset epoch the apply in flight was admitted under, so its projection is dropped if
    /// a Full reset came in between.
    private var applyEpoch: UInt64?
    /// Approve is waiting for editors to settle; it may still start an apply.
    private var approving = false
    private var backgroundTask = UIBackgroundTaskIdentifier.invalid
    /// Called once the model has nothing in flight, so the hub can let a closed one go.
    var onSettled: (() -> Void)?

    /// The pause row that carries Continue: the latest one, while the session is still paused.
    /// An Undo notice after it does not end the pause.
    var continuableRowId: String? {
        guard phase == .paused else { return nil }
        return rows.last(where: \.isPaused)?.id
    }

    /// Whether the model may still write its conversation or the notes.
    var isBusy: Bool { runInFlight || approving || !undoing.isEmpty }

    /// A new chat. Opening one reads nothing, so it may run on the main actor.
    convenience init(newIn store: NotesStore) {
        let funnel = ChatEventFunnel()
        // Only the Rust store can refuse a fresh conversation, and it has no input to refuse.
        let session = try! store.vault.openChat(conversation: nil, listener: funnel)
        self.init(store: store, session: session, funnel: funnel)
    }

    /// A saved conversation, opened off the main actor: one saved mid-apply is settled against
    /// the vault under the store's lock, which sync may hold for a while. A file the core
    /// refuses (a newer version, a corrupt file) opens as a new chat. Nothing is saved: the
    /// caller saves once it keeps the model, so the settled verdict is on disk.
    static func open(store: NotesStore, conversationJson: String) async -> ChatModel {
        let vault = store.vault
        let funnel = ChatEventFunnel()
        let session = await Task.detached(priority: .userInitiated) {
            (try? vault.openChat(conversation: conversationJson, listener: funnel))
                ?? (try! vault.openChat(conversation: nil, listener: funnel))
        }.value
        return ChatModel(store: store, session: session, funnel: funnel)
    }

    private init(store: NotesStore, session: ChatSession, funnel: ChatEventFunnel) {
        self.store = store
        self.funnel = funnel
        self.session = session
        let summary = session.summary()
        conversationId = summary.id
        cost = summary.cost
        rows = session.transcript().map { row(for: $0) }
        // A run cut off before this was saved ends on an Interrupted reply in the core's
        // transcript, which carries the Retry.
        phase = session.phase()
        lastContextTokens = session.contextTokens()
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
        guard !text.isEmpty, !working, admits() else { return }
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
        runInFlight = true
        rows.append(.user(ChatUserRow(id: makeId(), text: text)))
        draft = ""
        working = true
        phase = .running
        save()
    }

    /// Stops the run, or dismisses the proposal awaiting approval.
    func stop() {
        // Dismissing ends the run that proposed it: a Finished event follows.
        if session.phase() == .awaitingApproval { runInFlight = true }
        session.stop(interrupted: false)
    }

    func approve() async {
        guard !working, admits() else { return }
        banner = nil
        working = true
        let epoch = store.resetEpoch
        approving = true
        defer {
            approving = false
            settled()
        }
        if !(await waitForEditorsToSettle()) {
            working = false
            banner = "A note is still saving. Try again in a moment."
            return
        }
        // Rechecked after the wait: a Full reset may have started, or even finished, during it.
        guard admits(since: epoch) else {
            working = false
            return
        }
        configure()
        do {
            try session.approve()
            applyEpoch = epoch
            runInFlight = true
            phase = .applying
        } catch {
            working = false
            banner = chatErrorText(error)
        }
    }

    func reject(reason: String?) {
        guard !working, admits() else { return }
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
        runInFlight = true
        working = true
        phase = .running
    }

    func resume() {
        guard !working, admits() else { return }
        banner = nil
        configure()
        do {
            try session.resume()
        } catch {
            banner = chatErrorText(error)
            return
        }
        runInFlight = true
        working = true
        phase = .running
    }

    func undo(proposalId: String) async {
        guard !working, !undoing.contains(proposalId), admits() else { return }
        banner = nil
        // Busy from here, so Full reset waits for this undo rather than wiping under it.
        undoing.insert(proposalId)
        defer {
            undoing.remove(proposalId)
            settled()
        }
        let epoch = store.resetEpoch
        if !(await waitForEditorsToSettle()) {
            banner = "A note is still saving. Try again in a moment."
            return
        }
        guard admits(since: epoch) else { return }
        let session = session
        do {
            let report = try await Task.detached { try session.undo(proposalId: proposalId) }.value
            store.applyAgentMutations(report.mutations, epoch: epoch)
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

    /// The conversation is no longer on screen. A reply still streaming is stopped; a
    /// proposal awaiting approval and a pause stay as they are for when it is reopened, and an
    /// apply or undo in flight finishes (the hub keeps this model as the conversation's only
    /// writer until then). The state is saved first, unless the conversation is deleted.
    func close(discarding: Bool = false) {
        if discarding {
            discarded = true
            funnel.discard()
        }
        closed = true
        if session.phase() == .running { session.stop(interrupted: false) }
        save()
        if !isBusy { endBackgroundTask() }
        settled()
    }

    /// The hub reopens a closed model whose work was still in flight.
    func reopen() {
        guard !discarded else { return }
        closed = false
        ChatConversationFiles.currentId = conversationId
    }

    /// Full reset started: admit nothing more, and stop a streaming reply.
    func retire() {
        retired = true
        if session.phase() == .running { session.stop(interrupted: false) }
    }

    func unretire() {
        retired = false
    }

    /// Ends the event stream; the hub calls it once the model is closed and settled.
    func endStream() {
        funnel.finish()
    }

    // MARK: Saving and suspension

    /// Writes the conversation as the Rust core exports it. An empty chat has no file.
    func save() {
        guard !discarded, !rows.isEmpty else { return }
        // A failed save leaves the previous file; the next event saves again.
        // Through the funnel: during an apply this export must not land after a newer save of
        // the apply's (it carries the operations landed).
        let session = session
        try? funnel.write(id: conversationId) { session.exportConversation() }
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
            runInFlight = false
            endBackgroundTask()
            save()
            settled()
        case .proposalApplied(let proposalId, let mutations, let applied, let total, let failure):
            store.applyAgentMutations(mutations, epoch: applyEpoch ?? store.resetEpoch)
            applyEpoch = nil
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
            runInFlight = false
            endBackgroundTask()
            save()
            settled()
        case .failed(let failure):
            rows.append(.failure(ChatFailureRow(id: makeId(), failure: failure)))
            // A save-before-apply that failed ends no run: the proposal still waits.
            phase = session.phase()
            working = false
            // A failure that leaves the proposal awaiting approval ends the run with no
            // Finished; any other is followed by Finished.
            if session.phase() == .awaitingApproval {
                runInFlight = false
                applyEpoch = nil
                settled()
            }
            endBackgroundTask()
            save()
        case .finished(let end):
            finish(end)
        }
    }

    private func finish(_ end: ChatRunEnd) {
        working = false
        runInFlight = false
        applyEpoch = nil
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
            // Cut off between replies: an empty Interrupted reply carries the Retry, as the
            // core records it in the conversation.
            rows.append(
                .reply(
                    ChatReplyRow(
                        id: makeId(), text: "", reasoning: "", usage: nil, end: .interrupted)))
        }
        if end == .stopped || end == .interrupted {
            updateProposal(status: .dismissed) { $0 == .pending }
        }
        save()
        settled()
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

    /// Whether an action may start: not during a Full reset, not on a deleted conversation,
    /// and, after a wait, not once a reset has happened since `epoch`.
    private func admits(since epoch: UInt64? = nil) -> Bool {
        if discarded || retired || store.resetting
            || (epoch.map { $0 != store.resetEpoch } ?? false)
        {
            banner = discarded ? nil : "Full reset is in progress."
            return false
        }
        return true
    }

    private func settled() {
        if !isBusy { onSettled?() }
    }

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

    fileprivate var isPaused: Bool {
        if case .paused = self { return true }
        return false
    }
}
