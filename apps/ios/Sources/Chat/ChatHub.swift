import Foundation
import UIKit

/// Owns the chat model so popping and re-pushing the chat screen keeps the conversation.
@MainActor
final class ChatHub: ObservableObject {
    private var current: ChatModel?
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
            note(UIApplication.didEnterBackgroundNotification) {
                $0.current?.appDidEnterBackground()
            },
            note(UIApplication.willEnterForegroundNotification) {
                $0.current?.appWillEnterForeground()
            },
            note(.chatStopRequested) { $0.current?.stop() },
            note(.chatConversationsCleared) { hub in
                hub.current?.close(discarding: true)
                hub.current = nil
                hub.objectWillChange.send()
            },
        ]
    }

    /// The open conversation; the first call after launch reopens the last one.
    func model(store: NotesStore) -> ChatModel {
        if let current { return current }
        let json = ChatConversationFiles.currentId.flatMap { ChatConversationFiles.read(id: $0) }
        let created = ChatModel(store: store, conversationJson: json)
        current = created
        return created
    }

    func startNew(store: NotesStore) {
        current?.close()
        current = ChatModel(store: store, conversationJson: nil)
        objectWillChange.send()
    }

    func openConversation(id: String, store: NotesStore) {
        if current?.conversationId == id { return }
        guard let json = ChatConversationFiles.read(id: id) else { return }
        current?.close()
        current = ChatModel(store: store, conversationJson: json)
        objectWillChange.send()
    }

    func deleteConversation(id: String, store: NotesStore) {
        if current?.conversationId == id {
            current?.close(discarding: true)
            ChatConversationFiles.delete(id: id)
            current = ChatModel(store: store, conversationJson: nil)
            objectWillChange.send()
        } else {
            ChatConversationFiles.delete(id: id)
        }
    }

    /// The models the account can use, from the cache unless `refresh`.
    func models(refresh: Bool = false) async throws -> [ChatModelInfo] {
        if !refresh, let cachedModels { return cachedModels }
        let today = Self.isoDay.string(from: Date())
        let fetched = try await Task.detached { try chatModels(todayIso: today) }.value
        cachedModels = fetched
        return fetched
    }

    private static let isoDay: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()
}
