package com.futo.notes.storage

import com.futo.notes.StorageFolderChoice
import com.futo.notes.ui.PickedDeviceFolder
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class VaultDirectoryTest {
    @get:Rule val temporary = TemporaryFolder()

    @Test
    fun confirmingTheDefaultOnFirstRunCreatesIt() {
        val defaultFolder = File(temporary.root, "FUTO Notes")
        val picked = PickedDeviceFolder(null, defaultFolder)
        assertEquals(defaultFolder, picked.displayFolder)
        assertFalse(defaultFolder.exists())

        val choice = StorageFolderChoice(StorageMode.DEVICE, picked.chosenFolder, picked.displayFolder)
        assertTrue(prepareVaultDirectory(choice.root, choice.mayCreate))
        assertTrue(defaultFolder.isDirectory)
    }

    @Test
    fun aFileBlockingTheDefaultCannotBeOpened() {
        val blocked = temporary.newFile("Notes")
        assertFalse(prepareVaultDirectory(blocked, mayCreate = true))
        assertTrue(blocked.isFile)
    }

    @Test
    fun aVanishedExistingFolderIsNotRecreated() {
        val folder = temporary.newFolder("Notes")
        assertTrue(folder.delete())

        assertFalse(prepareVaultDirectory(folder, mayCreate = false))
        assertFalse(folder.exists())
        assertTrue(prepareVaultDirectory(folder, mayCreate = true))
        assertTrue(folder.isDirectory)
    }

    @Test
    fun missingBuiltInAppStorageCanReopenInPlace() {
        val appStorage = File(temporary.root, "app-notes")
        val choice = StorageFolderChoice(StorageMode.APP, null, appStorage)
        assertTrue(choice.isCurrentAppStorage(StorageMode.APP, appStorage))
        assertFalse(choice.isCurrentAppStorage(StorageMode.DEVICE, appStorage))
        assertFalse(choice.isCurrentAppStorage(StorageMode.APP, File(temporary.root, "other")))
        assertFalse(choice.isCurrentAppStorage(StorageMode.APP, null))
        assertFalse(appStorage.exists())
        assertTrue(prepareVaultDirectory(choice.root, choice.mayCreate))
        assertTrue(appStorage.isDirectory)
    }
}
