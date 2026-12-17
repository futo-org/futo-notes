package com.futo.notes.ui

import android.content.Context
import android.os.Build
import android.os.storage.StorageManager
import androidx.annotation.RequiresApi
import com.futo.notes.storage.FolderOwnerRefusal
import com.futo.notes.storage.FolderRefusal
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.canCreateFiles
import com.futo.notes.storage.folderRefusal
import com.futo.notes.storage.isOtherAppsFolder
import com.futo.notes.storage.touchesFolder
import java.io.File

/** A storage space the picker starts from: internal storage, an SD card. */
internal data class StorageSpace(val name: String, val root: File)

/** Why the picker steps into a subfolder or doesn't. Decided once per listing, off-main:
 *  `canRead` is a disk probe, too slow to ask of every row while composing. */
internal enum class FolderEntryState {
    OPENABLE,

    /** Another app's folder: Android 11+ refuses to list it, so it is checked before readability. */
    OTHER_APPS,
    UNREADABLE,
}

/** One subfolder row of the picker: the folder and everything its row shows about it. */
internal data class FolderEntry(val folder: File, val state: FolderEntryState) {
    val openable: Boolean get() = state == FolderEntryState.OPENABLE
}

/** What one folder holds, read off-main for the folder it names ([folder]).
 *  [canCreateInside]: a folder made here could hold notes. Neither reads whether the folder can
 *  be written: that writes a probe file, so it waits for Use ([canCreateFiles]). */
internal data class FolderListing(
    val folder: File,
    val entries: List<FolderEntry>,
    val refusal: FolderRefusal?,
    val canCreateInside: Boolean,
)

/** Device storage, and so this picker, is Android 11+ only ([NotesStorage.deviceModeSupported]). */
@RequiresApi(Build.VERSION_CODES.R)
internal fun storageSpaces(context: Context): List<StorageSpace> =
    context.getSystemService(StorageManager::class.java).storageVolumes.mapNotNull { volume ->
        volume.directory?.let { StorageSpace(volume.getDescription(context), it) }
    }

internal fun File.isIn(root: File): Boolean = path == root.path || path.startsWith(root.path + "/")

internal fun segmentsUnder(folder: File, spaces: List<StorageSpace>): List<String>? =
    spaces.firstOrNull { folder.isIn(it.root) }?.let { space ->
        folder.path.removePrefix(space.root.path).split('/').filter(String::isNotEmpty)
    }

/** A subfolder the picker can step into is readable and not another app's. Other apps' folders
 *  are told apart without probing the disk. */
internal fun folderEntry(folder: File, spaces: List<StorageSpace>, canRead: (File) -> Boolean = File::canRead): FolderEntry =
    FolderEntry(
        folder,
        when {
            segmentsUnder(folder, spaces)?.let(::isOtherAppsFolder) == true -> FolderEntryState.OTHER_APPS
            !canRead(folder) -> FolderEntryState.UNREADABLE
            else -> FolderEntryState.OPENABLE
        },
    )

/** Disk I/O: the visible subfolders of [folder] and whether notes may go there. */
internal fun readFolder(folder: File, spaces: List<StorageSpace>): FolderListing {
    val entries = (folder.listFiles { file -> file.isDirectory && !file.name.startsWith(".") } ?: emptyArray())
        .sortedBy { it.name.lowercase() }
        .map { folderEntry(it, spaces) }
    val segments = segmentsUnder(folder, spaces).orEmpty()
    val production = NotesStorage.defaultDeviceRoot(isDevBuild = false)
    fun refusalFor(candidate: File, candidateSegments: List<String>, owner: FolderOwnerRefusal?) = folderRefusal(
        segments = candidateSegments,
        isWritable = true,
        touchesProductionNotes = NotesStorage.isDevBuild && touchesFolder(candidate, production),
        owner = owner,
    )
    // Which build marked the folder, and the folders around it (M3): read here, off-main.
    val owner = NotesStorage.folderOwnerRefusal(folder)
    // Any name stands in for the folder the user would make: the rules read
    // only where it sits. The mark is read for that new folder, not for [folder]:
    // a production folder somewhere below [folder] (Documents holds the production
    // notes folder) must not stop an unrelated sibling being made beside it.
    val newFolder = File(folder, "new")
    val canCreateInside =
        refusalFor(newFolder, segments + "new", NotesStorage.folderOwnerRefusal(newFolder)) == null
    return FolderListing(folder, entries, refusalFor(folder, segments, owner), canCreateInside)
}
