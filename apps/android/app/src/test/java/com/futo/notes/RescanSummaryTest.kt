package com.futo.notes

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.futo_notes_ffi.NoteMetadata
import uniffi.futo_notes_ffi.NoteSnapshot

class RescanSummaryTest {
    private fun item(id: String, modifiedMs: Long) =
        NoteItem(id, id, "", modifiedMs, "", "", emptyList())

    private fun scanned(id: String, modifiedMs: Long) =
        NoteMetadata(id, id, "", modifiedMs, "", "", emptyList())

    @Test
    fun nothingChangedReportsNothing() {
        val scan = NoteSnapshot(listOf(scanned("a", 1)), listOf("F"))
        assertNull(buildRescanSummary(listOf(item("a", 1)), listOf("F"), scan))
    }

    @Test
    fun anotherAppsEditsAddsAndDeletesAreReportedAsAPeers() {
        val summary = buildRescanSummary(
            known = listOf(item("edited", 1), item("same", 1), item("gone", 1)),
            knownFolders = emptyList(),
            scan = NoteSnapshot(
                listOf(scanned("edited", 2), scanned("same", 1), scanned("added", 5)),
                emptyList(),
            ),
        )!!
        assertEquals(listOf("edited", "added"), summary.updatedIds)
        assertEquals(listOf("gone"), summary.deletedIds)
        assertEquals(summary.updatedIds, summary.peerUpdatedIds)
        assertEquals(summary.deletedIds, summary.peerDeletedIds)
    }

    @Test
    fun aFolderOnlyChangeStillReports() {
        val scan = NoteSnapshot(emptyList(), listOf("New"))
        val summary = buildRescanSummary(emptyList(), listOf("Old"), scan)!!
        assertEquals(emptyList<String>(), summary.updatedIds)
        assertEquals(emptyList<String>(), summary.deletedIds)
    }
}
