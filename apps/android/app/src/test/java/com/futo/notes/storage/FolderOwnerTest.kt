package com.futo.notes.storage

import java.io.File
import java.nio.file.Files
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
                FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER -> "unmarked-synced-folder"
                else -> error("decide never answers $refusal")
            }
            assertEquals(case.getString("name"), case.getString("expected"), got)
        }
    }

    @Test
    fun `the claim rule answers the shared cross-platform cases`() {
        val cases = JSONObject(File("../../../tests/conformance/folder-owner.json").readText()).getJSONArray("claimCases")
        assertTrue("shared fixture has claim cases", cases.length() >= 8)
        for (index in 0 until cases.length()) {
            val case = cases.getJSONObject(index)
            val got = when (
                FolderOwner.claimAction(
                    ownIdentifier = case.getString("ownIdentifier"),
                    marker = if (case.isNull("marker")) null else case.getString("marker"),
                )
            ) {
                FolderOwner.ClaimAction.LEAVE -> "leave"
                FolderOwner.ClaimAction.WRITE -> "write"
                FolderOwner.ClaimAction.REFUSE -> "refuse"
            }
            assertEquals(case.getString("name"), case.getString("expected"), got)
        }
    }

    @Test
    fun `claiming writes the identifier and the own mark is accepted`() {
        val notes = folder()
        assertNull(FolderOwner.claim(dev, notes))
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
    fun `a production build is never refused and takes over a dev mark`() {
        val notes = folder()
        FolderOwner.claim(dev, notes)
        assertNull(FolderOwner.refusal(prod, notes, isOwnDefault = false))
        // Dev first, production second: its claim wins, so the dev build that marked the
        // folder first now refuses it, even with production sync state in it.
        assertNull(FolderOwner.claim(prod, notes))
        assertEquals("$prod\n", File(notes, FolderOwner.OWNER_MARKER_FILE).readText())
        File(notes, ".e2ee-state.json").writeText("{}")
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, notes, isOwnDefault = false))
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.claim(dev, notes))
        assertEquals("the re-mark leaves no temp file", listOf(".e2ee-state.json", FolderOwner.OWNER_MARKER_FILE), notes.list()!!.sorted())
        val unmarked = folder("unmarked")
        assertNull(FolderOwner.claim(prod, unmarked))
        assertEquals("$prod\n", File(unmarked, FolderOwner.OWNER_MARKER_FILE).readText())
    }

    /** A crash between creating the mark and writing it leaves it zero-length: no mark, as the shared fixture says. */
    @Test
    fun `an empty or blank mark beside sync state counts as no mark`() {
        for ((label, blank) in listOf("empty" to "", "blank" to "  \n\n")) {
            val notes = folder("blank-$label")
            File(notes, FolderOwner.OWNER_MARKER_FILE).writeText(blank)
            File(notes, ".e2ee-state.json").writeText("{}")
            assertEquals(label, FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER, FolderOwner.refusal(dev, notes, isOwnDefault = false))
            val sub = File(notes, "Sub").apply { mkdirs() }
            assertEquals("$label ancestor", FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER, FolderOwner.refusal(dev, sub, isOwnDefault = false))
            assertEquals("$label subfolder", FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER, FolderOwner.refusal(dev, notes.parentFile!!, isOwnDefault = false))
            assertNull("its own default is exempt", FolderOwner.refusal(dev, notes, isOwnDefault = true))
            assertNull(FolderOwner.refusal(prod, notes, isOwnDefault = false))
            File(notes, ".e2ee-state.json").delete()
            assertNull(FolderOwner.refusal(dev, notes, isOwnDefault = false))
            File(notes, FolderOwner.OWNER_MARKER_FILE).delete()
        }
    }

    @Test
    fun `a blank mark is written over when claiming`() {
        val notes = folder()
        File(notes, FolderOwner.OWNER_MARKER_FILE).writeText("")
        assertNull(FolderOwner.claim(dev, notes))
        assertEquals("$dev\n", File(notes, FolderOwner.OWNER_MARKER_FILE).readText())
    }

    @Test
    fun `claiming strictly reports a mark it could not write`() {
        val notes = folder()
        assertEquals(FolderOwner.ClaimResult.Claimed, FolderOwner.claimResult(dev, notes))
        assertEquals(FolderOwner.ClaimResult.Vanished, FolderOwner.claimResult(dev, File(tmp.root, "gone")))
        // A folder that takes no new file: the first mark cannot be created.
        val locked = folder("locked")
        assertTrue(locked.setWritable(false))
        try {
            // Root in some CI sandboxes ignores the mode; the failure is only asserted where it applies.
            val enforced = runCatching { File(locked, "probe").createNewFile() }.isFailure
            if (enforced) {
                assertTrue(FolderOwner.claimResult(dev, locked) is FolderOwner.ClaimResult.WriteFailed)
                assertEquals(
                    FolderOwner.Unverified.MarkNotWritten,
                    FolderOwner.claimAndVerify(dev, locked, isOwnDefault = false),
                )
                // The best-effort form still lets the build go on.
                assertNull(FolderOwner.claim(dev, locked))
            }
        } finally {
            locked.setWritable(true)
        }
    }

    /** What a migration asks of its copy before the source can go. */
    @Test
    fun `a migrated copy is claimed and must pass the launch check`() {
        val copy = folder("copy")
        File(copy, "note.md").writeText("hello")
        File(copy, ".e2ee-state.json").writeText("{}")
        assertNull(FolderOwner.claimAndVerify(dev, copy, isOwnDefault = false))
        assertEquals("$dev\n", File(copy, FolderOwner.OWNER_MARKER_FILE).readText())
        // A production-owned destination is refused, never overwritten.
        val owned = folder("owned")
        FolderOwner.claim(prod, owned)
        assertEquals(
            FolderOwner.Unverified.Refused(FolderOwnerRefusal.PRODUCTION_FOLDER),
            FolderOwner.claimAndVerify(dev, owned, isOwnDefault = false),
        )
        // A copy past the walk cap is what a launch refuses, so the move is not made.
        val wide = folder("wide-copy")
        repeat(FolderOwner.MAX_DESCENDANT_FOLDERS + 1) { File(wide, "f$it").mkdirs() }
        assertEquals(
            FolderOwner.Unverified.Refused(FolderOwnerRefusal.TREE_TOO_LARGE),
            FolderOwner.claimAndVerify(dev, wide, isOwnDefault = false),
        )
        // A production build is never refused by the walk.
        assertNull(FolderOwner.claimAndVerify(prod, wide, isOwnDefault = false))
    }

    @Test
    fun `a dev build never overwrites a production mark when claiming`() {
        val notes = folder()
        FolderOwner.claim(prod, notes)
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.claim(dev, notes))
        assertEquals("$prod\n", File(notes, FolderOwner.OWNER_MARKER_FILE).readText())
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
    fun `a folder inside or holding the production folder is refused at any depth`() {
        val outer = folder("outer")
        val inner = File(outer, "Notes").apply { mkdirs() }
        val deeper = File(inner, "Deeper").apply { mkdirs() }
        FolderOwner.claim(prod, inner)
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, outer, isOwnDefault = false))
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, deeper, isOwnDefault = false))
        assertNull(FolderOwner.refusal(prod, outer, isOwnDefault = false))
    }

    @Test
    fun `a folder two or more levels above the production folder is refused`() {
        val grandparent = folder("grandparent")
        val vault = File(grandparent, "a/b/c/Notes").apply { mkdirs() }
        FolderOwner.claim(prod, vault)
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, grandparent, isOwnDefault = false))
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, File(grandparent, "a"), isOwnDefault = false))
        val elsewhere = File(grandparent, "elsewhere").apply { mkdirs() }
        assertNull(FolderOwner.refusal(dev, elsewhere, isOwnDefault = false))
    }

    @Test
    fun `a folder inside or holding an unmarked synced vault is refused by dev`() {
        val vault = folder("legacy")
        val sub = File(vault, "Work").apply { mkdirs() }
        File(vault, ".e2ee-state.json").writeText("{}")
        assertEquals(FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER, FolderOwner.refusal(dev, sub, isOwnDefault = false))
        val parent = folder("legacy-parent")
        File(File(parent, "Notes").apply { mkdirs() }, ".app-state.json").writeText("{}")
        assertEquals(FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER, FolderOwner.refusal(dev, parent, isOwnDefault = false))
    }

    @Test
    fun `a production folder wins over an unmarked synced one whichever sorts first`() {
        for ((prodName, syncedName) in listOf("a-prod" to "z-synced", "z-prod" to "a-synced")) {
            val outer = folder("both-$prodName")
            File(File(outer, syncedName).apply { mkdirs() }, ".e2ee-state.json").writeText("{}")
            val prodFolder = File(outer, prodName).apply { mkdirs() }
            FolderOwner.claim(prod, prodFolder)
            assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, outer, isOwnDefault = false))
            prodFolder.deleteRecursively()
            assertEquals(FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER, FolderOwner.refusal(dev, outer, isOwnDefault = false))
        }
    }

    @Test
    fun `a walk past the folder cap refuses a dev build with a reason`() {
        val wide = folder("wide")
        repeat(FolderOwner.MAX_DESCENDANT_FOLDERS + 1) { File(wide, "f$it").mkdirs() }
        assertEquals(FolderOwnerRefusal.TREE_TOO_LARGE, FolderOwner.refusal(dev, wide, isOwnDefault = false))
        assertNull(FolderOwner.refusal(prod, wide, isOwnDefault = false))
    }

    @Test
    fun `dot folders are not walked and symlinked folders are not followed`() {
        val notes = folder("dots")
        val hidden = File(notes, ".git/Notes").apply { mkdirs() }
        FolderOwner.claim(prod, hidden)
        val elsewhere = folder("elsewhere-prod")
        FolderOwner.claim(prod, elsewhere)
        Files.createSymbolicLink(File(notes, "link").toPath(), elsewhere.toPath())
        assertNull(FolderOwner.refusal(dev, notes, isOwnDefault = false))
    }

    @Test
    fun `a folder reached through a symlinked ancestor is judged where it is`() {
        val real = folder("real")
        val vault = File(real, "Notes").apply { mkdirs() }
        val sub = File(vault, "Sub").apply { mkdirs() }
        FolderOwner.claim(prod, vault)
        val home = folder("home")
        Files.createSymbolicLink(File(home, "shortcut").toPath(), real.toPath())
        val through = File(home, "shortcut/Notes/Sub")
        assertTrue(through.isDirectory)
        assertEquals(sub.canonicalPath, through.canonicalPath)
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, through, isOwnDefault = false))
    }

    @Test
    fun `claiming never writes through a symlinked mark`() {
        val notes = folder("link-mark")
        val victim = File(folder("victim"), "precious.txt").apply { writeText("keep me") }
        Files.createSymbolicLink(File(notes, FolderOwner.OWNER_MARKER_FILE).toPath(), victim.toPath())
        assertEquals(FolderOwnerRefusal.UNSAFE_MARKER, FolderOwner.claim(dev, notes))
        assertEquals("keep me", victim.readText())
        assertEquals(FolderOwnerRefusal.UNSAFE_MARKER, FolderOwner.refusal(dev, notes, isOwnDefault = false))
        // A production build leaves it alone and is not refused.
        assertNull(FolderOwner.claim(prod, notes))
        assertEquals("keep me", victim.readText())
        // A dangling link is no different, and its target is never created.
        val dangling = folder("dangling")
        val target = File(dangling, "nothing")
        Files.createSymbolicLink(File(dangling, FolderOwner.OWNER_MARKER_FILE).toPath(), target.toPath())
        assertEquals(FolderOwnerRefusal.UNSAFE_MARKER, FolderOwner.claim(dev, dangling))
        assertFalse(target.exists())
    }

    @Test
    fun `a mark that is a directory is unsafe`() {
        val notes = folder("dir-mark")
        File(notes, FolderOwner.OWNER_MARKER_FILE).mkdirs()
        assertEquals(FolderOwnerRefusal.UNSAFE_MARKER, FolderOwner.claim(dev, notes))
    }

    @Test
    fun `claiming never creates a vanished folder and the mark is no note`() {
        val gone = File(tmp.root, "gone")
        assertNull(FolderOwner.claim(dev, gone))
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
            FolderRefusal.SYNCED_UNMARKED,
            folderRefusal(listOf("Documents", "Mine"), true, false, FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER),
        )
        assertEquals(
            FolderRefusal.UNVERIFIABLE_FOLDER,
            folderRefusal(listOf("Documents", "Mine"), true, false, FolderOwnerRefusal.TREE_TOO_LARGE),
        )
        assertEquals(
            FolderRefusal.UNVERIFIABLE_FOLDER,
            folderRefusal(listOf("Documents", "Mine"), true, false, FolderOwnerRefusal.UNSAFE_MARKER),
        )
        assertNull(folderRefusal(listOf("Documents", "Mine"), true, false, null))
    }

    /** Where New folder is allowed reads the folder it would make, so a production folder somewhere below does not stop a sibling. */
    @Test
    fun `a production folder below Documents does not forbid a new folder beside it`() {
        val documents = folder("Documents")
        val production = File(documents, "FUTO Notes").apply { mkdirs() }
        FolderOwner.claim(prod, production)
        // The listing of Documents itself is refused (it holds production notes) ...
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, documents, isOwnDefault = false))
        // ... but a new folder made in it is judged where it would sit.
        assertNull(FolderOwner.refusal(dev, File(documents, "new"), isOwnDefault = false))
        // Inside the production folder, none may be made.
        assertEquals(FolderOwnerRefusal.PRODUCTION_FOLDER, FolderOwner.refusal(dev, File(production, "new"), isOwnDefault = false))
    }
}
