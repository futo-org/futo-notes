import Foundation

extension NotesStore {
    /// Apply the vault mutations a chat run or undo committed, the way a hand edit's would be.
    func applyAgentMutations(_ mutations: [NoteMutation]) {
        for mutation in mutations {
            applyMutation(mutation, expectedEpoch: resetEpoch)
        }
        if !mutations.isEmpty { onLocalChange?() }
    }
}
