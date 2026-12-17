package com.futo.notes.storage

import com.futo.notes.localization.LocalizedMessage

internal enum class StorageSwitchFailureStage {
    MIGRATION,
    ACTIVATION,
}

internal fun storageSwitchFailureStage(
    decision: NotesStorage.StorageSwitchDecision,
): StorageSwitchFailureStage =
    if (decision.commitPreference) {
        StorageSwitchFailureStage.ACTIVATION
    } else {
        StorageSwitchFailureStage.MIGRATION
    }

internal fun storageSwitchFailureMessage(stage: StorageSwitchFailureStage): LocalizedMessage =
    LocalizedMessage(
        when (stage) {
            StorageSwitchFailureStage.MIGRATION -> "storage.android.migrationFailed"
            StorageSwitchFailureStage.ACTIVATION -> "storage.android.activationFailed"
        },
    )

/**
 * Why a copy's destination was not switched to, as the picker words it: the sentence
 * that follows [storageSwitchFailureMessage]'s "could not be moved. The original notes
 * are unchanged." when [FolderOwner.claimAndVerify] refused it.
 */
internal fun unverifiedDestinationReason(unverified: FolderOwner.Unverified): String = when (unverified) {
    FolderOwner.Unverified.MarkNotWritten -> "storage.folderPicker.refusal.notWritable"
    is FolderOwner.Unverified.Refused -> when (unverified.refusal) {
        FolderOwnerRefusal.PRODUCTION_FOLDER -> "storage.folderPicker.refusal.productionNotes"
        FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER -> "storage.folderPicker.refusal.syncedUnmarked"
        FolderOwnerRefusal.TREE_TOO_LARGE, FolderOwnerRefusal.UNSAFE_MARKER ->
            "storage.folderPicker.refusal.unverifiable"
    }
}
