package com.futo.notes.storage

import java.io.File
import java.io.IOException

/** Why the folder picker won't keep notes in a folder, each with its own sentence. */
enum class FolderRefusal {
    /** The top of a storage space (internal storage, an SD card), not a folder in it. */
    VOLUME_ROOT,

    /** The system's `Android` folder: writable, but its `data` child refuses notes. */
    ANDROID_FOLDER,

    /** `Android/data` and `Android/obb`: other apps' files, closed to All-files access. */
    OTHER_APPS,

    /** A debug build next to the production notes folder (M3). */
    PRODUCTION_NOTES,

    /** A development build on an unmarked folder that already syncs: maybe the production app's. */
    SYNCED_UNMARKED,

    /** A development build on a folder it cannot prove is free of production notes: too many subfolders, or an owner mark that is a link. */
    UNVERIFIABLE_FOLDER,

    NOT_WRITABLE,
}

/**
 * Whether the picker may keep notes in a folder, from facts the caller already
 * read off the disk. [segments] is the folder's path under its storage space's
 * top; [isWritable] comes from actually creating a file there, because
 * `File.canWrite` can be wrong under scoped storage. A folder failing several
 * rules gets the first one's reason.
 */
fun folderRefusal(
    segments: List<String>,
    isWritable: Boolean,
    touchesProductionNotes: Boolean,
    owner: FolderOwnerRefusal? = null,
): FolderRefusal? = when {
    segments.isEmpty() -> FolderRefusal.VOLUME_ROOT
    isAndroidFolder(segments) -> FolderRefusal.ANDROID_FOLDER
    isOtherAppsFolder(segments) -> FolderRefusal.OTHER_APPS
    touchesProductionNotes || owner == FolderOwnerRefusal.PRODUCTION_FOLDER -> FolderRefusal.PRODUCTION_NOTES
    owner == FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER -> FolderRefusal.SYNCED_UNMARKED
    owner == FolderOwnerRefusal.TREE_TOO_LARGE || owner == FolderOwnerRefusal.UNSAFE_MARKER ->
        FolderRefusal.UNVERIFIABLE_FOLDER
    !isWritable -> FolderRefusal.NOT_WRITABLE
    else -> null
}

/** The `Android` folder at the top of a storage space. Case-blind, like shared storage. */
fun isAndroidFolder(segments: List<String>): Boolean =
    segments.size == 1 && segments[0].equals("Android", ignoreCase = true)

/** Inside `Android/data` or `Android/obb`, which the picker cannot even list. */
fun isOtherAppsFolder(segments: List<String>): Boolean =
    segments.size >= 2 &&
        segments[0].equals("Android", ignoreCase = true) &&
        (segments[1].equals("data", ignoreCase = true) || segments[1].equals("obb", ignoreCase = true))

/**
 * Whether [candidate] is [protected], is inside it, or holds it further down.
 * A debug build refuses all three for the production notes folder: the note
 * engine walks the whole tree, so `Documents` opens `Documents/FUTO Notes` too
 * (M3). Compared by path segment, so `FUTO Notes2` is not `FUTO Notes`, and
 * case-blind, as shared storage is: `futo notes` opens the same folder.
 */
fun touchesFolder(candidate: String, protected: String): Boolean {
    val candidateSegments = pathSegments(candidate)
    val protectedSegments = pathSegments(protected)
    val shared = minOf(candidateSegments.size, protectedSegments.size)
    return (0 until shared).all { candidateSegments[it].equals(protectedSegments[it], ignoreCase = true) }
}

/**
 * [touchesFolder] on what the files really are: symlinks resolved and the
 * names Android gives primary shared storage (`/sdcard`, `/storage/self/primary`,
 * `/storage/emulated/0`) folded into one, so a spelling the picker or a saved
 * preference could carry never slips past the dev/prod guard (M3).
 */
fun touchesFolder(candidate: File, protected: File): Boolean =
    touchesFolder(canonicalSpelling(candidate), canonicalSpelling(protected))

/** The path [file] resolves to, with the primary-storage aliases folded to `/storage/emulated/0`. */
fun canonicalSpelling(file: File): String =
    foldPrimaryStorageAlias(resolved(File(foldPrimaryStorageAlias(resolved(file)))))

private fun resolved(file: File): String =
    try {
        file.canonicalPath
    } catch (_: IOException) {
        file.absolutePath
    }

private val PRIMARY_STORAGE_ALIASES = listOf("/storage/self/primary", "/storage/emulated/0", "/mnt/sdcard", "/sdcard")

private fun foldPrimaryStorageAlias(path: String): String {
    val alias = PRIMARY_STORAGE_ALIASES.firstOrNull { path == it || path.startsWith("$it/") } ?: return path
    return "/storage/emulated/0" + path.removePrefix(alias)
}

private fun pathSegments(path: String): List<String> = path.split('/').filter(String::isNotEmpty)
