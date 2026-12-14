import Foundation
import Testing

@testable import FutoNotesNative

@MainActor
@Suite("Chat hub selection")
struct ChatHubSelectionTests {
    @Test("an open still in flight does not replace a New chat chosen after it")
    func newChatWinsOverAnEarlierOpen() async throws {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent(
            "chat-hub-selection-\(UUID().uuidString)")
        let root = scratch.appendingPathComponent("notes")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let savedCurrent = ChatConversationFiles.currentId
        let store = NotesStore(
            notesRoot: root, searchIndex: scratch.appendingPathComponent("index"))
        // A saved conversation to open: one exported straight from the core.
        let funnel = ChatEventFunnel()
        let saved = try store.vault.openChat(conversation: nil, listener: funnel)
        let savedId = saved.summary().id
        try ChatConversationFiles.write(json: saved.exportConversation(), id: savedId)
        defer {
            ChatConversationFiles.delete(id: savedId)
            ChatConversationFiles.currentId = savedCurrent
            try? FileManager.default.removeItem(at: scratch)
        }
        let hub = ChatHub()

        let opening = Task { await hub.openConversation(id: savedId, store: store) }
        await Task.yield()
        hub.startNew(store: store)
        let chosen = try #require(hub.current).conversationId
        await opening.value

        #expect(hub.current?.conversationId == chosen)
        #expect(chosen != savedId)
    }
}
