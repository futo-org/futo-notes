import Foundation

extension NotesStore {
    /// Projects the vault mutations a chat apply or undo committed. `epoch` is the reset epoch
    /// the apply or undo was admitted under: work admitted before a Full reset projects
    /// nothing after it.
    ///
    /// Open editors hear about it the way they hear about a sync: through `localTreeChanged`,
    /// which also makes the Rust editor session follow a rename and is serialized with sync and
    /// foreground refreshes. Then the sync loop is told, like after a hand edit.
    func applyAgentMutations(_ mutations: [NoteMutation], epoch: UInt64) {
        guard !mutations.isEmpty, epoch == resetEpoch, !resetting else { return }
        for mutation in mutations {
            applyMutation(mutation, expectedEpoch: epoch)
        }
        localTreeChanged(Self.agentChangeSummary(mutations))
        onLocalChange?()
    }

    /// The notes a batch of agent mutations changed, in the shape sync reports a cycle's
    /// local writes in. Renames are the ones the engine reported performing.
    nonisolated static func agentChangeSummary(_ mutations: [NoteMutation]) -> SyncSummary {
        var renamed: [RenamePair] = []
        var updated: [String] = []
        var deleted: [String] = []
        for mutation in mutations {
            renamed += mutation.renamed
            let movedAway = Set(mutation.renamed.map(\.fromId))
            updated += mutation.upserted.map(\.note.id)
            updated += mutation.relinked
            deleted += mutation.removed.filter { !movedAway.contains($0) }
        }
        var seen = Set<String>()
        updated = updated.filter { seen.insert($0).inserted }
        return SyncSummary(
            uploaded: 0, downloaded: 0, deleted: 0, conflicts: 0,
            localWritesApplied: UInt32(clamping: updated.count + deleted.count),
            failures: [], failureMessage: nil, updatedIds: updated, deletedIds: deleted,
            peerUpdatedIds: [], peerDeletedIds: [], renamed: renamed, writeRefusal: nil)
    }
}
