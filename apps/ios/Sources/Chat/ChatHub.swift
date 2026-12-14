import Foundation
import UIKit

/// Owns the chat models so popping and re-pushing the chat screen keeps the conversation.
///
/// One writer per conversation: a model closed while its apply, undo or run is still going
/// stays in `writers` until that work ends, and reopening its conversation reuses it rather
/// than opening a second session on the same file.
@MainActor
final class ChatHub: ObservableObject {
    private var current: ChatModel?
    /// The open model and every closed one still working, by conversation id.
    private var writers: [String: ChatModel] = [:]
    /// Set by Full reset until it ends: no model admits an apply or undo.
    private var retired = false
    /// The model list, fetched once per app session.
    private var cachedModels: [ChatModelInfo]?

    private var observers: [NSObjectProtocol] = []

    init() {
        let center = NotificationCenter.default
        let note = { (name: Notification.Name, action: @escaping @MainActor (ChatHub) -> Void) in
            center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { if let self { action(self) } }
            }
        }
        // The hub lives as long as the app, so these observers are never removed.
        observers = [
            note(UIApplication.didEnterBackgroundNotification) { hub in
                for writer in hub.writers.values { writer.appDidEnterBackground() }
            },
            note(UIApplication.willEnterForegroundNotification) { hub in
                for writer in hub.writers.values { writer.appWillEnterForeground() }
            },
            note(.chatStopRequested) { hub in
                for writer in hub.writers.values { writer.stop() }
            },
            note(.chatConversationsCleared) { hub in
                for writer in hub.writers.values { writer.close(discarding: true) }
                hub.current = nil
                hub.prune()
                hub.objectWillChange.send()
            },
        ]
    }

    /// The open conversation; the first call after launch reopens the last one.
    func model(store: NotesStore) -> ChatModel {
        if let current { return current }
        let id = ChatConversationFiles.currentId
        if let id, let writer = writers[id] {
            writer.reopen()
            current = writer
            return writer
        }
        let json = id.flatMap { ChatConversationFiles.read(id: $0) }
        return install(ChatModel(store: store, conversationJson: json))
    }

    func startNew(store: NotesStore) {
        closeCurrent()
        install(ChatModel(store: store, conversationJson: nil))
        objectWillChange.send()
    }

    func openConversation(id: String, store: NotesStore) {
        if current?.conversationId == id { return }
        if let writer = writers[id] {
            // Still finishing work from when it was last open: that model is the conversation.
            closeCurrent()
            writer.reopen()
            current = writer
            objectWillChange.send()
            return
        }
        guard let json = ChatConversationFiles.read(id: id) else { return }
        closeCurrent()
        install(ChatModel(store: store, conversationJson: json))
        objectWillChange.send()
    }

    func deleteConversation(id: String, store: NotesStore) {
        // Discarded before the delete: no late event from this conversation's model, open or
        // closed, may write the file back.
        writers[id]?.close(discarding: true)
        ChatConversationFiles.delete(id: id)
        if current?.conversationId == id {
            current = nil
            install(ChatModel(store: store, conversationJson: nil))
            objectWillChange.send()
        }
        prune()
    }

    /// The model writing `id`'s file, if one is open or still working.
    func writer(id: String) -> ChatModel? { writers[id] }

    // MARK: Full reset

    /// Full reset's first step: no new apply or undo is admitted, runs stop, and any apply or
    /// undo already writing notes finishes. True once nothing is working; the models are then
    /// saved and dropped, and their files go only when the reset clears chat, so a reset that
    /// fails before that keeps every conversation. False after `timeout`: nothing was dropped
    /// and chat works again.
    func retireForReset(timeout: Duration = .seconds(30)) async -> Bool {
        retired = true
        for writer in writers.values { writer.retire() }
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        while writers.values.contains(where: \.isBusy) {
            guard clock.now < deadline else {
                finishReset()
                return false
            }
            try? await Task.sleep(for: .milliseconds(50))
        }
        for writer in writers.values { writer.close() }
        current = nil
        prune()
        objectWillChange.send()
        return true
    }

    /// The reset is over, wiped or not: chat admits changes again.
    func finishReset() {
        guard retired else { return }
        retired = false
        for writer in writers.values { writer.unretire() }
    }

    // MARK: Models

    /// The models the account can use, from the cache unless `refresh`.
    func models(refresh: Bool = false) async throws -> [ChatModelInfo] {
        if !refresh, let cachedModels { return cachedModels }
        let today = Self.isoDay.string(from: Date())
        let fetched = try await Task.detached { try chatModels(todayIso: today) }.value
        cachedModels = fetched
        return fetched
    }

    @discardableResult
    private func install(_ model: ChatModel) -> ChatModel {
        if retired { model.retire() }
        model.onSettled = { [weak self] in self?.prune() }
        writers[model.conversationId] = model
        current = model
        return model
    }

    private func closeCurrent() {
        current?.close()
        current = nil
        prune()
    }

    /// Lets go of closed models with nothing left to do, which ends their event streams.
    private func prune() {
        for (id, writer) in writers where writer !== current && !writer.isBusy {
            writers[id] = nil
            writer.endStream()
        }
    }

    private static let isoDay: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()
}
