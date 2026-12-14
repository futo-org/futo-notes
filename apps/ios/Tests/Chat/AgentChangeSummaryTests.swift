import Testing

@testable import FutoNotesNative

/// Agent applies and undos reach an open editor the way a sync cycle's writes do.
@Suite("Agent change summary")
struct AgentChangeSummaryTests {
    private static func note(_ id: String) -> UpsertedNote {
        UpsertedNote(
            note: NoteMetadata(
                id: id, title: id, folder: "", modifiedMs: 0, preview: "", richPreview: "",
                tags: []),
            position: 0)
    }

    private static func mutation(
        upserted: [String] = [], removed: [String] = [], renamed: [RenamePair] = [],
        relinked: [String] = []
    ) -> NoteMutation {
        NoteMutation(
            upserted: upserted.map(note), removed: removed, renamed: renamed, folders: [],
            finalId: upserted.first, finalFolder: nil, relinked: relinked, finalBody: nil,
            warnings: [])
    }

    @Test("a rename is followed as a rename, not read as a delete")
    func renameIsFollowed() {
        let summary = NotesStore.agentChangeSummary([
            Self.mutation(
                upserted: ["Plan 2", "Index"], removed: ["Plan"],
                renamed: [RenamePair(fromId: "Plan", toId: "Plan 2")], relinked: ["Index"])
        ])
        #expect(summary.renamed.map { "\($0.fromId) -> \($0.toId)" } == ["Plan -> Plan 2"])
        #expect(summary.deletedIds.isEmpty)
        #expect(summary.updatedIds == ["Plan 2", "Index"])
        #expect(OpenNoteChange(summary: summary).affects("Plan"))
        #expect(OpenNoteChange(summary: summary).affects("Index"))
    }

    @Test("edits, creates and deletes across one batch")
    func batch() {
        let summary = NotesStore.agentChangeSummary([
            Self.mutation(upserted: ["Edited"]),
            Self.mutation(upserted: ["Created"]),
            Self.mutation(removed: ["Gone"]),
            Self.mutation(upserted: ["Edited"]),
        ])
        #expect(summary.updatedIds == ["Edited", "Created"])
        #expect(summary.deletedIds == ["Gone"])
        #expect(summary.renamed.isEmpty)
    }
}
