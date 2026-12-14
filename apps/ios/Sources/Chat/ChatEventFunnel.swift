import Foundation

/// Receives the agent's callbacks on a runtime thread and yields them, in order, into one stream.
/// Also writes the save the core asks for before an apply, which must not wait for the UI.
/// `@unchecked`: `discarded` is only read or written under `lock`.
final class ChatEventFunnel: ChatListener, @unchecked Sendable {
    let stream: AsyncStream<ChatEvent>
    private let continuation: AsyncStream<ChatEvent>.Continuation
    private let lock = NSLock()
    private var discarded = false

    init() {
        var captured: AsyncStream<ChatEvent>.Continuation!
        stream = AsyncStream { captured = $0 }
        continuation = captured
    }

    func onEvent(event: ChatEvent) {
        continuation.yield(event)
    }

    /// On the apply's own thread, before the vault changes and after each operation lands
    /// (under the note store's lock: touch only the conversation file). The file is written
    /// when this returns, so a kill mid-apply reopens a conversation that knows what it was
    /// applying and how far it got. Throwing stops the apply there.
    func saveBeforeApply(conversationId: String, conversationJson: String) throws {
        lock.lock()
        defer { lock.unlock() }
        guard !discarded else {
            throw ChatError.Store(reason: "the conversation was deleted")
        }
        do {
            try ChatConversationFiles.write(json: conversationJson, id: conversationId)
        } catch let error as ChatError {
            throw error
        } catch {
            throw ChatError.Store(reason: error.localizedDescription)
        }
    }

    /// An ordinary save: `export` is taken and written in one turn with the apply's saves, so
    /// an export taken before an apply's newer save is written before it, never after.
    func write(id: String, export: () -> String) throws {
        lock.lock()
        defer { lock.unlock() }
        guard !discarded else { return }
        try ChatConversationFiles.write(json: export(), id: id)
    }

    /// The conversation was deleted: a later save must not write it back. Waits for a save
    /// in progress, so the caller's delete comes after it.
    func discard() {
        lock.lock()
        discarded = true
        lock.unlock()
    }

    /// Ends the stream, so the consuming task finishes.
    func finish() {
        continuation.finish()
    }
}
