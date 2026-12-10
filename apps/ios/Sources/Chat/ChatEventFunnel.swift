import Foundation

/// Receives the agent's callbacks on a runtime thread and yields them, in order, into one stream.
final class ChatEventFunnel: ChatListener {
    let stream: AsyncStream<ChatEvent>
    private let continuation: AsyncStream<ChatEvent>.Continuation

    init() {
        var captured: AsyncStream<ChatEvent>.Continuation!
        stream = AsyncStream { captured = $0 }
        continuation = captured
    }

    func onEvent(event: ChatEvent) {
        continuation.yield(event)
    }

    /// Ends the stream, so the consuming task finishes.
    func finish() {
        continuation.finish()
    }
}
