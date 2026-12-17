package com.futo.notes.storage

import org.junit.Assert.assertEquals
import org.junit.Test

class UnverifiedDestinationReasonTest {
    @Test
    fun `every reason a copy is not switched to has its own picker sentence`() {
        assertEquals(
            "storage.folderPicker.refusal.notWritable",
            unverifiedDestinationReason(FolderOwner.Unverified.MarkNotWritten),
        )
        val expected = mapOf(
            FolderOwnerRefusal.PRODUCTION_FOLDER to "storage.folderPicker.refusal.productionNotes",
            FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER to "storage.folderPicker.refusal.syncedUnmarked",
            FolderOwnerRefusal.TREE_TOO_LARGE to "storage.folderPicker.refusal.unverifiable",
            FolderOwnerRefusal.UNSAFE_MARKER to "storage.folderPicker.refusal.unverifiable",
        )
        for (refusal in FolderOwnerRefusal.entries) {
            assertEquals(refusal.name, expected[refusal], unverifiedDestinationReason(FolderOwner.Unverified.Refused(refusal)))
        }
    }
}
