package com.futo.notes.storage

import com.futo.notes.localization.LocalizedMessage

internal enum class StorageAdoptionFailure {
    SYNC_END_FAILED,
    DESTINATION_UNAVAILABLE,
    DESTINATION_NESTED,
    JOURNAL_CLEAR_FAILED,
    PREFERENCE_SAVE_FAILED,
}

internal fun storageAdoptionFailureMessage(failure: StorageAdoptionFailure): LocalizedMessage =
    LocalizedMessage(
        when (failure) {
            StorageAdoptionFailure.SYNC_END_FAILED -> "storage.android.syncEndFailed"
            StorageAdoptionFailure.DESTINATION_UNAVAILABLE -> "storage.android.folderUnavailable"
            StorageAdoptionFailure.DESTINATION_NESTED -> "storage.android.folderNested"
            StorageAdoptionFailure.JOURNAL_CLEAR_FAILED -> "storage.android.adoptionRecordFailed"
            StorageAdoptionFailure.PREFERENCE_SAVE_FAILED ->
                "storage.android.adoptionPreferenceFailed"
        },
    )
