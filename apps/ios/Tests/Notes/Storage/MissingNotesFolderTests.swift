import Foundation
import Testing

@testable import FutoNotesNative

/// A vanished notes folder shuts down sync before the store can recreate it.
@MainActor
@Suite("NotesStore missing notes folder")
struct MissingNotesFolderTests {
    @Test("sync is told, and ended, before the folder is made again")
    func syncEndsBeforeTheFolderIsRecreated() async throws {
        let base = FileManager.default.temporaryDirectory
            .appendingPathComponent("missing-folder-\(UUID().uuidString)", isDirectory: true)
        let notes = base.appendingPathComponent("notes", isDirectory: true)
        try FileManager.default.createDirectory(at: notes, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: base) }
        let store = NotesStore(
            notesRoot: notes, searchIndex: base.appendingPathComponent("index", isDirectory: true))
        for _ in 0..<500 where !store.hasBootstrapped {
            try await Task.sleep(for: .milliseconds(10))
        }
        var events: [String] = []
        store.onRootMissingChanged = { events.append($0 ? "missing" : "back") }
        store.beforeReopeningNotesFolder = {
            let exists = FileManager.default.fileExists(atPath: notes.path)
            events.append(exists ? "synced-stopped-after-recreate" : "sync-stopped")
        }

        try FileManager.default.removeItem(at: notes)
        store.reportSaveFailure(NoteError.VaultRootMissing)
        #expect(store.rootMissing)
        await store.startWithEmptyNotesFolder()

        #expect(events == ["missing", "sync-stopped", "back"])
        #expect(FileManager.default.fileExists(atPath: notes.path))
    }

    @Test("a launch over a gone notes folder makes it again and never reports it missing")
    func aLaunchMakesTheFolderAgain() async throws {
        let base = FileManager.default.temporaryDirectory
            .appendingPathComponent("missing-at-launch-\(UUID().uuidString)", isDirectory: true)
        let notes = base.appendingPathComponent("notes", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: base) }
        var flips: [Bool] = []

        let store = NotesStore(
            notesRoot: notes, searchIndex: base.appendingPathComponent("index", isDirectory: true))
        store.onRootMissingChanged = { flips.append($0) }
        for _ in 0..<500 where !store.hasBootstrapped {
            try await Task.sleep(for: .milliseconds(10))
        }

        #expect(store.hasBootstrapped)
        #expect(!store.rootMissing)
        #expect(flips.isEmpty)
        #expect(FileManager.default.fileExists(atPath: notes.path))
    }
}
