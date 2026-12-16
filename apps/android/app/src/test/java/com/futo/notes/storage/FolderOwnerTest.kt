package com.futo.notes.storage

import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * A dev build and a production install never open each other's notes folder
 * (M3). The cases are `tests/conformance/folder-owner.json`, the same ones the
 * Rust rule (`futo_notes_core::files::folder_owner`) is tested against; the rest
 * runs the rule on real folders.
 */
class FolderOwnerTest {
    @get:Rule val tmp = TemporaryFolder()

    private val prod = "com.futo.notes"
    private val dev = "com.futo.notes.dev"

    private fun folder(name: String = "notes"): File = File(tmp.root, name).apply { mkdirs() }

    @Test
    fun `the rule answers the shared cross-platform cases`() {
        val cases = JSONObject(File("../../../tests/conformance/folder-owner.json").readText()).getJSONArray("cases")
        assertTrue("shared fixture has cases", cases.length() >= 10)
        for (index in 0 until cases.length()) {
            val case = cases.getJSONObject(index)
            val refusal = FolderOwner.decide(
                ownIdentifier = case.getString("ownIdentifier"),
                marker = if (case.isNull("marker")) null else case.getString("marker"),
                hasSyncState = case.getBoolean("hasSyncState"),
                isOwnDefault = case.getBoolean("isOwnDefault"),
            )
            val got = when (refusal) {
                null -> "accept"
                FolderOwnerRefusal.PRODUCTION_FOLDER -> "production-folder"
                FolderOwnerRefusal.DEV_FOLDER -> "dev-folder"
                FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER -> "unmarked-synced-folder"
            }
            assertEquals(case.getString("name"), case.getString("expected"), got)
        }
    }

    @Test
    fun `claiming writes the identifier and the own mark is accepted`() {
        val notes = folder()
        assertTrue(FolderOwner.claim(dev, notes))
        assertEquals("$dev\n", File(notes, FolderOwner.OWNER_MARKER_FILE).readText())
        assertNull(FolderOwner.refusal(dev, notes, isOwnDefault = false))
    }

    @Test
    fun `a dev build refuses a folder a production install marked`() {
        val notes = folder()
        FolderOwner.claim(prod, notes)
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, notes, isOwnDefault = false))
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, notes, isOwnDefault = true))
    }

    @Test
    fun `a production build refuses a folder a dev build marked`() {
        val notes = folder()
        FolderOwner.claim(dev, notes)
        assertEquals(FolderOwnerRefusal.DEV_FOLDER, FolderOwner.refusal(prod, notes, isOwnDefault = false))
    }

    @Test
    fun `an unmarked folder with sync state is refused by dev unless it is its default`() {
        val notes = folder()
        File(notes, ".e2ee-state.json").writeText("{}")
        assertEquals(FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER, FolderOwner.refusal(dev, notes, isOwnDefault = false))
        assertNull(FolderOwner.refusal(dev, notes, isOwnDefault = true))
        assertNull(FolderOwner.refusal(prod, notes, isOwnDefault = false))
    }

    @Test
    fun `a folder inside or holding the other builds folder is refused`() {
        val outer = folder("outer")
        val inner = File(outer, "Notes").apply { mkdirs() }
        val deeper = File(inner, "Deeper").apply { mkdirs() }
        FolderOwner.claim(prod, inner)
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, outer, isOwnDefault = false))
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, deeper, isOwnDefault = false))
        assertNull(FolderOwner.refusal(prod, outer, isOwnDefault = false))
    }

    @Test
    fun `claiming never creates a vanished folder and the mark is no note`() {
        val gone = File(tmp.root, "gone")
        assertFalse(FolderOwner.claim(dev, gone))
        assertFalse(gone.exists())
        assertTrue("dotfile: the scan, note list and sync skip it", FolderOwner.OWNER_MARKER_FILE.startsWith("."))
    }

    @Test
    fun `a dev build refuses a production-marked folder through the picker rules`() {
        assertEquals(
            FolderRefusal.PRODUCTION_NOTES,
            folderRefusal(listOf("Documents", "Mine"), true, false, FolderOwnerRefusal.PRODUCTION_FOLDER),
        )
        assertEquals(
            FolderRefusal.DEVELOPMENT_NOTES,
            folderRefusal(listOf("Documents", "Mine"), true, false, FolderOwnerRefusal.DEV_FOLDER),
        )
        assertEquals(
            FolderRefusal.SYNCED_UNMARKED,
            folderRefusal(listOf("Documents", "Mine"), true, false, FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER),
        )
        assertNull(folderRefusal(listOf("Documents", "Mine"), true, false, null))
    }
}
