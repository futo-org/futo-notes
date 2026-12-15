import Foundation

/// The only native owner of the Rust local-note store. Every blocking FFI call
/// runs on this actor, never on the main actor.
actor NoteVault {
    /// `nonisolated(unsafe)`: the UniFFI handle is thread-safe (the Rust
    /// object is Send + Sync), and `waitUntilSearchReady` must reach it
    /// without queueing on this actor. Every other use stays actor-isolated.
    nonisolated(unsafe) private let core: NoteStore

    private var generation: UInt64 = 0
    private func requireGeneration(_ epoch: UInt64) throws {
        guard epoch == generation else { throw NSError(domain: "NotesStore", code: 1) }
    }

    /// Told when an engine call finds the notes folder gone. Set once by the
    /// owning store before its first call.
    nonisolated(unsafe) var onRootMissing: @Sendable () -> Void = {}

    init(notesRoot: String) {
        core = NoteStore(notesRoot: notesRoot)
    }

    /// Every engine call that can find the notes folder gone goes through this, so the store
    /// shows the missing-folder screen whichever verb noticed first.
    private func checked<T>(_ call: () throws -> T) throws -> T {
        do {
            return try call()
        } catch NoteError.VaultRootMissing {
            onRootMissing()
            throw NoteError.VaultRootMissing
        } catch EditorSessionError.VaultRootMissing {
            onRootMissing()
            throw EditorSessionError.VaultRootMissing
        }
    }

    func bootstrap(indexDir: String, order: NoteSortOrder) throws -> NoteBootstrap {
        try checked { try core.bootstrap(indexDir: indexDir, order: order) }
    }

    func setSortOrder(_ order: NoteSortOrder) throws -> NoteSnapshot {
        try checked { try core.setSortOrder(order: order) }
    }

    func scan() throws -> NoteSnapshot { try checked { try core.scan() } }

    /// One read of a note for its editor: its first screens and its session both come from it
    /// (#392). Read-only file I/O that must not queue behind `openEditor` on this actor, since
    /// what it shows is what shows while that runs.
    nonisolated func readForEditor(_ id: String) -> EditorNoteRead {
        core.readForEditor(id: id)
    }

    /// A crash report with this vault's user data replaced by placeholders; nil means skip it,
    /// never show or send the unscrubbed text. Walks the vault read-only, so it does not queue
    /// on this actor ahead of bootstrap, note opens and saves; call it off the main thread.
    nonisolated func scrubCrashReport(filename: String, reportJson: String) -> String? {
        core.scrubCrashReport(filename: filename, reportJson: reportJson)
    }

    /// A long note's first screens (nil for a short one).
    nonisolated func quickOpenView(_ read: EditorNoteRead) -> EditorQuickView? {
        core.quickOpenView(read: read)
    }

    /// The Rust editor session owns the note's exact bytes and saves them itself: here the bytes
    /// `read` holds, and a write since is merged or parked by its first save.
    func openEditor(_ read: EditorNoteRead) throws -> NativeEditorSession {
        try checked { try core.openEditorRead(read: read) }
    }

    /// A chat session over this vault's store. Callbacks run on an agent runtime thread.
    nonisolated func openChat(conversation: String?, listener: ChatListener) throws -> ChatSession {
        try core.openChat(conversationJson: conversation, listener: listener)
    }

    /// A missing note reads as empty; one that exists but cannot be decoded
    /// throws, so it never opens as a blank page.
    func read(_ id: String) throws -> String { try checked { try core.read(id: id) } }
    func exists(_ id: String) -> Bool { core.exists(id: id) }
    func readIfExists(_ id: String) throws -> String? {
        return try checked { try core.readIfExists(id: id) }
    }

    func refreshExternalChanges(_ summary: SyncSummary) throws -> NoteMutation {
        return try checked {
            try core.refreshExternalChanges(
                updatedIds: summary.updatedIds,
                deletedIds: summary.deletedIds,
                renamed: summary.renamed
            )
        }
    }

    func write(_ id: String, content: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.write(id: id, content: content) }
    }

    /// THE draft-saving verb (persist-or-park, ADR-0001 / issue #37): the
    /// engine resolves every save surprise itself — wrote / converged /
    /// recreated at the original id / parked as a conflict copy — under its
    /// own per-workflow serialization, and returns the disposition plus the
    /// mutation to project. This replaced the Swift-side
    /// writeIfUnchanged → createIfAbsent → park composition, whose
    /// check-then-act windows spanned FFI calls (PKT-10 P1a/P1b).
    func flushDraft(_ id: String, base: String, content: String, epoch: UInt64) throws
        -> FlushDraftResult
    {
        try requireGeneration(epoch)
        return try checked { try core.flushDraft(id: id, base: base, content: content) }
    }

    func createNote(title: String, folder: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.createNote(title: title, folder: folder, content: "") }
    }

    func delete(_ id: String, epoch: UInt64, onlyIfEmpty: Bool = false) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked {
            onlyIfEmpty ? try core.deleteIfEmpty(id: id) : try core.delete(id: id)
        }
    }

    func rename(oldId: String, newId: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.rename(oldId: oldId, newId: newId) }
    }

    func moveNote(_ id: String, folder: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.moveNote(id: id, folder: folder) }
    }

    func createFolder(_ path: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.createFolder(path: path) }
    }

    func renameFolder(from: String, to: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.renameFolder(from: from, to: to) }
    }

    func moveFolder(from: String, destinationParent: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.moveFolder(from: from, destinationParent: destinationParent) }
    }

    func deleteFolder(_ folder: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.deleteFolder(folder: folder) }
    }

    func deleteFolderAndNotes(_ folder: String, epoch: UInt64) throws -> NoteMutation {
        try requireGeneration(epoch)
        return try checked { try core.deleteFolderAndNotes(folder: folder) }
    }

    func search(_ query: String, limit: UInt32) throws -> [SearchHit] {
        return try checked { try core.search(query: query, limit: limit) }
    }

    /// The engine wait blocks, so run it on overcommitting GCD rather than the
    /// Swift cooperative pool. `nonisolated` keeps it off the note-workflow
    /// actor queue (see `SearchReadinessWaitTests`).
    nonisolated func waitUntilSearchReady(timeoutMs: UInt64) async -> Bool {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async { [core] in
                continuation.resume(returning: core.waitUntilSearchReady(timeoutMs: timeoutMs))
            }
        }
    }

    /// Foreground refresh and error recovery. Normal sync projection uses the scoped engine verb.
    func refreshSnapshot() throws -> NoteSnapshot {
        core.rescan()
        return try checked { try core.scan() }
    }

    func reset(epoch: UInt64) throws {
        generation = epoch
        try checked { try core.reset() }
    }
}
