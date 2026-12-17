extension SyncManager {
    func haltForMissingNotesFolder() {
        guard !notesFolderMissing else { return }
        notesFolderMissing = true
        halting = Task {
            await waitUntilIdle()
            await pausing?.value
            await client?.stopLiveAndWait()
            forgetSession()
        }
    }

    func waitUntilHalted() async {
        await halting?.value
    }

    func finishMissingNotesFolderRecovery() {
        notesFolderMissing = false
        halting = nil
    }
}
