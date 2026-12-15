import Foundation

/// One saved conversation, as the list shows it.
struct ChatConversationEntry: Identifiable, Equatable {
    let id: String
    let title: String
    let updatedMs: Int64
    let cost: ChatConversationCost
}

extension Notification.Name {
    /// The chat was switched off or its key cleared: end the run in flight.
    static let chatStopRequested = Notification.Name("futo.chat.stopRequested")
    /// Posted after every saved conversation was deleted, so the open one is dropped.
    static let chatConversationsCleared = Notification.Name("futo.chat.conversationsCleared")
}

/// Conversations as files in the app's own storage, outside the vault. The content is exactly
/// the Rust export; Swift never parses it, and the OpenRouter key is never in it.
enum ChatConversationFiles {
    /// `Application Support/chat`, or the UI-test run's own copy of it.
    static func directory() -> URL {
        let support = FileManager.default.urls(
            for: .applicationSupportDirectory, in: .userDomainMask)[0]
        // The search index sits beside this directory in both layouts, so its resolver
        // already knows the UI-test run isolation.
        return AppLaunchConfiguration.resolveSearchIndex(
            environment: ProcessInfo.processInfo.environment,
            applicationSupportDirectory: support
        )
        .deletingLastPathComponent()
        .appendingPathComponent("chat", isDirectory: true)
    }

    /// The id of the conversation to reopen on launch.
    static var currentId: String? {
        get {
            let id = UserDefaults.standard.string(forKey: ChatSettings.conversationKey)
            return (id?.isEmpty ?? true) ? nil : id
        }
        set { UserDefaults.standard.set(newValue, forKey: ChatSettings.conversationKey) }
    }

    static func read(id: String) -> String? {
        guard let url = fileURL(id: id) else { return nil }
        return try? String(contentsOf: url, encoding: .utf8)
    }

    /// Throws when the file was not written; the previous file, if any, is left as it was.
    static func write(json: String, id: String) throws {
        guard let url = fileURL(id: id) else {
            throw ChatError.Store(reason: "\(id) is not a conversation id")
        }
        try FileManager.default.createDirectory(
            at: directory(), withIntermediateDirectories: true)
        try Data(json.utf8).write(to: url, options: .atomic)
    }

    static func delete(id: String) {
        guard let url = fileURL(id: id) else { return }
        try? FileManager.default.removeItem(at: url)
        if currentId == id { currentId = nil }
    }

    /// Full reset: every conversation goes, and the open one is forgotten. Throws when the
    /// directory is still there afterwards.
    static func clearAll() throws {
        let directory = directory()
        var failure: Error?
        do {
            try FileManager.default.removeItem(at: directory)
        } catch {
            if FileManager.default.fileExists(atPath: directory.path) { failure = error }
        }
        currentId = nil
        NotificationCenter.default.post(name: .chatConversationsCleared, object: nil)
        if let failure { throw failure }
    }

    /// Every readable conversation, newest first. Reads files, so call it off the main thread.
    static func list() -> [ChatConversationEntry] {
        let urls =
            (try? FileManager.default.contentsOfDirectory(
                at: directory(), includingPropertiesForKeys: nil)) ?? []
        return
            urls
            .filter { $0.pathExtension == "json" }
            .compactMap { url -> ChatConversationEntry? in
                guard let json = try? String(contentsOf: url, encoding: .utf8),
                    let summary = try? chatConversationSummary(json: json)
                else { return nil }
                return ChatConversationEntry(
                    id: summary.id, title: summary.title, updatedMs: summary.updatedMs,
                    cost: summary.cost)
            }
            .sorted { $0.updatedMs > $1.updatedMs }
    }

    /// Ids are the creation time in milliseconds; anything else is never a file name.
    private static func fileURL(id: String) -> URL? {
        guard !id.isEmpty,
            id.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") })
        else { return nil }
        return directory().appendingPathComponent("\(id).json")
    }
}
