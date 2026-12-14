import Foundation
import UIKit

/// Owns the chat models so popping and re-pushing the chat screen keeps the conversation.
///
/// One writer per conversation: a model closed while its apply, undo or run is still going
/// stays in `writers` until that work ends, and reopening its conversation reuses it rather
/// than opening a second session on the same file.
@MainActor
final class ChatHub: ObservableObject {
    /// The conversation on screen; nil until `openLast` has opened it.
    private(set) var current: ChatModel?
    /// Bumped by every choice of conversation (open, New chat, delete, reset), so an open
    /// still in flight from an earlier choice is dropped rather than replacing a later one.
    private var selection: UInt64 = 0
    /// The open model and every closed one still working, by conversation id.
    private var writers: [String: ChatModel] = [:]
    /// Set by Full reset until it ends: no model admits an apply or undo.
    private var retired = false
    /// The model list, fetched once per app session.
    private var cachedModels: [ChatModelInfo]?
    /// Hugging Face id → parameter count label, once looked up this session.
    private var sizes: [String: String]?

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
                hub.selection &+= 1
                for writer in hub.writers.values { writer.close(discarding: true) }
                hub.current = nil
                hub.prune()
                hub.objectWillChange.send()
            },
        ]
    }

    /// Opens the last conversation, or a new chat when there is none; once per app session.
    func openLast(store: NotesStore) async {
        guard current == nil else { return }
        let id = ChatConversationFiles.currentId
        if let id, let writer = writers[id] {
            writer.reopen()
            current = writer
            objectWillChange.send()
            return
        }
        if let id, let json = ChatConversationFiles.read(id: id),
            await open(id: id, json: json, store: store)
        {
            return
        }
        guard current == nil else { return }
        install(ChatModel(newIn: store))
        objectWillChange.send()
    }

    func startNew(store: NotesStore) {
        selection &+= 1
        closeCurrent()
        install(ChatModel(newIn: store))
        objectWillChange.send()
    }

    func openConversation(id: String, store: NotesStore) async {
        if current?.conversationId == id { return }
        selection &+= 1
        if let writer = writers[id] {
            // Still finishing work from when it was last open: that model is the conversation.
            closeCurrent()
            writer.reopen()
            current = writer
            objectWillChange.send()
            return
        }
        guard let json = ChatConversationFiles.read(id: id) else { return }
        await open(id: id, json: json, store: store)
    }

    /// Opens a saved conversation off the main actor, then shows it in place of the current one.
    /// False, with nothing changed, if another conversation was chosen, the conversation was
    /// deleted, or a Full reset happened while it opened: it is dropped unsaved.
    private func open(id: String, json: String, store: NotesStore) async -> Bool {
        selection &+= 1
        let chosen = selection
        let epoch = store.resetEpoch
        let model = await ChatModel.open(store: store, conversationJson: json)
        guard selection == chosen, store.resetEpoch == epoch,
            ChatConversationFiles.read(id: id) != nil
        else {
            model.close(discarding: true)
            model.endStream()
            return false
        }
        closeCurrent()
        install(model)
        // Opening may have settled an apply the app did not outlive: keep that verdict on disk.
        model.save()
        objectWillChange.send()
        return true
    }

    func deleteConversation(id: String, store: NotesStore) {
        selection &+= 1
        // Discarded before the delete: no late event from this conversation's model, open or
        // closed, may write the file back.
        writers[id]?.close(discarding: true)
        ChatConversationFiles.delete(id: id)
        if current?.conversationId == id {
            current = nil
            install(ChatModel(newIn: store))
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
        selection &+= 1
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

    /// The sizes the cache file already has, with no network.
    func cachedModelSizes() async -> [String: String] {
        if let sizes { return sizes }
        let path = Self.sizesCachePath
        return Self.labels(await Task.detached { chatCachedModelSizes(cachePath: path) }.value)
    }

    /// Looks up the sizes the cache lacks (Rust, six at a time) once per app session. Never
    /// throws: a size that could not be had is simply missing.
    func modelSizes(for models: [ChatModelInfo]) async -> [String: String] {
        if let sizes { return sizes }
        let ids = models.compactMap(\.huggingFaceId)
        let path = Self.sizesCachePath
        let found = Self.labels(
            await Task.detached { chatFetchModelSizes(huggingFaceIds: ids, cachePath: path) }.value)
        // An offline first open asks again next time; the Rust cache keeps what was found.
        if !found.isEmpty { sizes = found }
        return found
    }

    private static func labels(_ sizes: [ChatModelSize]) -> [String: String] {
        Dictionary(
            sizes.map { ($0.huggingFaceId, $0.label) }, uniquingKeysWith: { first, _ in first })
    }

    /// Beside the conversations directory, not in it, so clearing conversations keeps it.
    private static var sizesCachePath: String {
        ChatConversationFiles.directory().deletingLastPathComponent()
            .appendingPathComponent("chat-model-sizes.json").path
    }

    @discardableResult
    private func install(_ model: ChatModel) -> ChatModel {
        if retired { model.retire() }
        model.onSettled = { [weak self] in self?.prune() }
        writers[model.conversationId] = model
        current = model
        ChatConversationFiles.currentId = model.conversationId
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
