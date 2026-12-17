package com.futo.notes.storage

import org.junit.Assert.assertEquals
import org.junit.Test

class StorageAdoptionFailureMessageTest {
    @Test
    fun `every adoption failure keeps a distinct semantic message`() {
        assertEquals(
            "storage.android.syncEndFailed",
            storageAdoptionFailureMessage(StorageAdoptionFailure.SYNC_END_FAILED).path,
        )
        assertEquals(
            "storage.android.adoptionRecordFailed",
            storageAdoptionFailureMessage(StorageAdoptionFailure.JOURNAL_CLEAR_FAILED).path,
        )
        assertEquals(
            "storage.android.adoptionPreferenceFailed",
            storageAdoptionFailureMessage(StorageAdoptionFailure.PREFERENCE_SAVE_FAILED).path,
        )
        assertEquals(
            StorageAdoptionFailure.entries.size,
            StorageAdoptionFailure.entries.map { storageAdoptionFailureMessage(it).path }.toSet().size,
        )
    }
}
