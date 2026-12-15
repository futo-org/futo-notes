package com.futo.notes.storage

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FolderPickerRulesTest {
    private fun refusal(
        vararg segments: String,
        isWritable: Boolean = true,
        touchesProductionNotes: Boolean = false,
    ) = folderRefusal(segments.toList(), isWritable, touchesProductionNotes)

    @Test
    fun anOrdinaryWritableFolderIsAccepted() {
        assertNull(refusal("Documents", "Notes"))
        assertNull(refusal("Android", "media", "Notes"))
    }

    @Test
    fun theTopOfAStorageSpaceIsRefused() {
        assertEquals(FolderRefusal.VOLUME_ROOT, refusal())
    }

    @Test
    fun theSystemAndroidFolderIsRefusedButNotItsMediaFolder() {
        assertEquals(FolderRefusal.ANDROID_FOLDER, refusal("android"))
        assertNull(refusal("Android", "media"))
    }

    @Test
    fun otherAppsFoldersAreRefused() {
        assertEquals(FolderRefusal.OTHER_APPS, refusal("Android", "data"))
        assertEquals(FolderRefusal.OTHER_APPS, refusal("Android", "obb", "com.example"))
        assertTrue(isOtherAppsFolder(listOf("Android", "Data", "x")))
        assertFalse(isOtherAppsFolder(listOf("Documents", "data")))
    }

    @Test
    fun aDebugBuildNextToProductionNotesIsRefusedBeforeWritability() {
        assertEquals(
            FolderRefusal.PRODUCTION_NOTES,
            refusal("Documents", isWritable = false, touchesProductionNotes = true),
        )
    }

    @Test
    fun anUnwritableFolderIsRefused() {
        assertEquals(FolderRefusal.NOT_WRITABLE, refusal("Documents", isWritable = false))
    }

    @Test
    fun theProductionFolderItsInsideAndItsParentsAllTouchIt() {
        val production = "/storage/emulated/0/Documents/FUTO Notes"
        assertTrue(touchesFolder(production, production))
        assertTrue(touchesFolder("$production/Projects", production))
        assertTrue(touchesFolder("/storage/emulated/0/Documents", production))
        assertTrue(touchesFolder("/storage/emulated/0/documents/futo notes", production))
        assertFalse(touchesFolder("/storage/emulated/0/Documents/FUTO Notes2", production))
        assertFalse(touchesFolder("/storage/emulated/0/Download", production))
    }

    @Test
    fun everySpellingOfPrimaryStorageReachesTheProductionFolder() {
        val production = File("/storage/emulated/0/Documents/FUTO Notes")
        listOf(
            "/sdcard/Documents/FUTO Notes",
            "/storage/self/primary/Documents/FUTO Notes",
            "/storage/emulated/0/Documents/FUTO Notes",
            "/mnt/sdcard/Documents/FUTO Notes/Projects",
            "/sdcard/Documents",
            "/sdcard/Documents/../Documents/FUTO Notes",
        ).forEach { assertTrue(it, touchesFolder(File(it), production)) }
        assertFalse(touchesFolder(File("/sdcard/Documents/FUTO Notes Dev"), production))
        assertFalse(touchesFolder(File("/sdcard/Download"), production))
    }

    @Test
    fun aSymlinkIntoTheProductionFolderIsTheProductionFolder() {
        val root = Files.createTempDirectory("production-guard").toFile()
        val production = File(root, "Documents/FUTO Notes").apply { mkdirs() }
        val link = File(root, "elsewhere").toPath().also { Files.createSymbolicLink(it, production.toPath()) }.toFile()

        assertTrue(touchesFolder(link, production))
        assertTrue(touchesFolder(File(link, "Projects"), production))
        assertFalse(touchesFolder(File(root, "Documents/Other"), production))
        root.deleteRecursively()
    }
}
