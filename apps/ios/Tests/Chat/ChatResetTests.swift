import Foundation
import Testing

@testable import FutoNotesNative

@MainActor
@Suite("Chat and Full reset")
struct ChatResetTests {
    @Test("chat is retired before anything else, and a chat that will not settle stops the reset")
    func chatStillApplyingStopsTheReset() async {
        var events: [String] = []
        do {
            try await performFullReset(
                retireChat: {
                    events.append("retire")
                    return false
                },
                beginStoreReset: { events.append("closed") },
                disconnectSync: { events.append("disconnected") },
                resetStore: { events.append("reset") },
                clearLicense: { events.append("license") },
                clearChat: { events.append("chat") }
            )
            Issue.record("a reset went ahead under a chat apply")
        } catch {
            #expect(error is ChatStillApplyingError)
        }
        #expect(events == ["retire"])
    }

    @Test("chat data is cleared after the vault, and a failure to clear it fails the reset")
    func chatClearFailureIsReported() async {
        struct KeychainRefused: Error {}
        var events: [String] = []
        do {
            try await performFullReset(
                retireChat: {
                    events.append("retire")
                    return true
                },
                beginStoreReset: { events.append("closed") },
                disconnectSync: { events.append("disconnected") },
                resetStore: { events.append("reset") },
                clearLicense: { events.append("license") },
                clearChat: {
                    events.append("chat")
                    throw KeychainRefused()
                },
                resetIcon: { events.append("icon") }
            )
            Issue.record("a key that was not cleared was reported as reset")
        } catch {
            #expect(error is KeychainRefused)
        }
        #expect(events == ["retire", "closed", "disconnected", "reset", "license", "chat"])
    }

    @Test("an idle hub retires at once, and chat admits changes again afterwards")
    func idleHubRetires() async {
        let hub = ChatHub()
        #expect(await hub.retireForReset(timeout: .milliseconds(200)))
        hub.finishReset()
    }

    @Test("dictation audio left by a killed app is swept, and nothing else")
    func sweepsLeftoverDictation() throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("dictation-sweep-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let recording = ChatDictationFiles.newRecording(in: directory)
        try Data([1, 2, 3]).write(to: recording)
        let unrelated = directory.appendingPathComponent("chat-dictation-notes.txt")
        try Data().write(to: unrelated)

        #expect(ChatDictationFiles.sweepLeftovers(in: directory).isEmpty)
        #expect(!FileManager.default.fileExists(atPath: recording.path))
        #expect(FileManager.default.fileExists(atPath: unrelated.path))
    }
}
