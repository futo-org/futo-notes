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

    @Test("chat cleanup runs every step and reports audio it could not delete")
    func chatCleanupReportsLeftoverAudio() {
        var steps: [String] = []
        let leftover = URL(fileURLWithPath: "/tmp/chat-dictation-left.caf")
        do {
            try clearChatData(
                conversations: { steps.append("conversations") },
                dictation: {
                    steps.append("audio")
                    return [leftover]
                },
                key: { steps.append("key") },
                preferences: { steps.append("preferences") }
            )
            Issue.record("audio that was not deleted was reported as cleared")
        } catch let error as ChatAudioNotClearedError {
            #expect(error.files == [leftover])
        } catch {
            Issue.record("unexpected \(error)")
        }
        #expect(steps == ["conversations", "audio", "key", "preferences"])
    }

    @Test("Full reset clears the chat preferences, the custom prompt included")
    func chatPreferencesAreCleared() {
        let defaults = UserDefaults.standard
        let keys = [ChatSettings.systemPromptKey, ChatSettings.modelKey, ChatSettings.enabledKey]
        let saved = keys.map { defaults.object(forKey: $0) }
        defer { for (key, value) in zip(keys, saved) { defaults.set(value, forKey: key) } }
        ChatSettings.saveSystemPrompt("my private prompt")
        ChatSettings.model = "some/model"
        defaults.set(true, forKey: ChatSettings.enabledKey)

        ChatSettings.clearAll()

        // The app's own stored preferences; a simulator may also carry values in another
        // domain (launch arguments, the global domain) that no app can remove.
        let stored = defaults.persistentDomain(forName: Bundle.main.bundleIdentifier ?? "") ?? [:]
        for key in keys {
            #expect(stored[key] == nil, "\(key) is still stored")
        }
        #expect(ChatSettings.systemPrompt == nil)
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

        #expect(try ChatDictationFiles.sweepLeftovers(in: directory).isEmpty)
        #expect(!FileManager.default.fileExists(atPath: recording.path))
        #expect(FileManager.default.fileExists(atPath: unrelated.path))
    }

    // Codex round 4 M4: a temporary directory that cannot be listed is not reported as
    // swept, so Full reset cannot claim the audio is gone.
    @Test("a directory that cannot be listed fails the sweep instead of passing as empty")
    func unlistableDirectoryFailsTheSweep() throws {
        let notADirectory = FileManager.default.temporaryDirectory
            .appendingPathComponent("dictation-sweep-\(UUID().uuidString)")
        try Data([1]).write(to: notADirectory)
        defer { try? FileManager.default.removeItem(at: notADirectory) }

        #expect(throws: (any Error).self) {
            try ChatDictationFiles.sweepLeftovers(in: notADirectory)
        }
        let missing = notADirectory.appendingPathExtension("missing")
        #expect(try ChatDictationFiles.sweepLeftovers(in: missing).isEmpty)
    }

    @Test("chat cleanup reports a sweep that could not list the audio, after every step")
    func chatCleanupReportsAnUnlistedSweep() {
        struct Unlisted: Error {}
        var steps: [String] = []
        do {
            try clearChatData(
                conversations: { steps.append("conversations") },
                dictation: {
                    steps.append("audio")
                    throw Unlisted()
                },
                key: { steps.append("key") },
                preferences: { steps.append("preferences") }
            )
            Issue.record("audio that could not be listed was reported as cleared")
        } catch {
            #expect(error is Unlisted)
        }
        #expect(steps == ["conversations", "audio", "key", "preferences"])
    }
}
