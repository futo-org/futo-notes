package com.futo.notes.ui

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FolderListingTest {
    private val root = File("/storage/emulated/0")
    private val spaces = listOf(StorageSpace("Internal storage", root))

    @Test
    fun aThousandChildrenAreDecidedWithoutComposeAndProbedOncePerFolder() {
        val parent = File(root, "Documents")
        val children = (0 until 1000).map { File(parent, "folder $it") }
        var probes = 0
        val entries = children.map { folderEntry(it, spaces) { probes++; it.name != "folder 7" } }
        assertEquals(1000, entries.size)
        assertEquals(1000, probes)
        assertEquals(FolderEntryState.UNREADABLE, entries[7].state)
        assertTrue(entries.filterIndexed { i, _ -> i != 7 }.all { it.openable })
    }

    @Test
    fun otherAppsFoldersAreToldApartBeforeReadabilityAndNeverProbed() {
        val data = File(root, "Android/data")
        val entries = listOf(
            File(data, "com.example"),
            File(root, "Android/OBB/com.example"),
        ).map { folderEntry(it, spaces) { error("must not probe another app's folder") } }
        assertTrue(entries.all { it.state == FolderEntryState.OTHER_APPS })
        assertEquals(FolderEntryState.OPENABLE, folderEntry(File(root, "Android/media"), spaces) { true }.state)
        assertEquals(FolderEntryState.UNREADABLE, folderEntry(File(root, "Android/media"), spaces) { false }.state)
    }
}
