package com.futo.notes

import kotlinx.coroutines.launch

internal fun SyncManager.haltForMissingNotesFolder(): Unit {
    if (notesFolderMissing) return
    notesFolderMissing = true
    stopForMissingNotesFolder()
}

internal fun SyncManager.stopForMissingNotesFolder(): Unit {
    halting = scope.launch {
        storageMigrationGate.runAccessIfAvailable {
            awaitDrainingStops()
            client?.stopLiveAndWait()
            forgetSession()
        }
    }
}
