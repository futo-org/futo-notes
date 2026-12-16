package com.futo.notes.storage

import java.io.File
import java.io.IOException

/** Why a build must not open a notes folder. Mirrors Rust `OwnerRefusal`. */
enum class FolderOwnerRefusal {
    /** A development build, and the mark names a production install. */
    PRODUCTION_FOLDER,

    /** A production build, and the mark names a development build. */
    DEV_FOLDER,

    /** A development build, no mark, but sync state: possibly a production folder from an older build. */
    UNMARKED_SYNCED_FOLDER,
}

/**
 * Which kind of build owns a notes folder, so a dev build and a production
 * install never open each other's: Rust `futo_notes_core::files::folder_owner`,
 * the same rule, pinned by `tests/conformance/folder-owner.json`.
 *
 * Separate apps cannot read each other's preferences, so the folder carries the
 * mark: a hidden file, [OWNER_MARKER_FILE], holding the applicationId of the
 * build that last opened it. Note scan, note list and sync all skip dotfiles,
 * so it is never a note and never uploaded. A folder with no mark is the user's
 * unless a dev build would open it with sync state in it (a production folder
 * from before marks): the dev build declines it, except its own default folder.
 */
object FolderOwner {
    const val OWNER_MARKER_FILE = ".futo-notes-owner"

    private val SYNC_STATE_FILES = listOf(".e2ee-state.json", ".app-state.json", ".e2ee-ancestry.json")

    fun isDevIdentifier(identifier: String): Boolean = identifier.endsWith(".dev")

    /** The identifier a mark's text names: its first non-blank line, trimmed. */
    fun parseMarker(text: String): String? =
        text.lineSequence().map(String::trim).firstOrNull(String::isNotEmpty)

    /** THE rule. [marker] is the mark's text, null when absent; the other two matter only without a mark. */
    fun decide(
        ownIdentifier: String,
        marker: String?,
        hasSyncState: Boolean,
        isOwnDefault: Boolean,
    ): FolderOwnerRefusal? {
        val ownIsDev = isDevIdentifier(ownIdentifier)
        val owner = marker?.let(::parseMarker)
        return when {
            owner != null && isDevIdentifier(owner) == ownIsDev -> null
            owner != null && ownIsDev -> FolderOwnerRefusal.PRODUCTION_FOLDER
            owner != null -> FolderOwnerRefusal.DEV_FOLDER
            ownIsDev && hasSyncState && !isOwnDefault -> FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER
            else -> null
        }
    }

    private fun markerOf(folder: File): String? =
        try {
            File(folder, OWNER_MARKER_FILE).takeIf(File::isFile)?.readText()
        } catch (_: IOException) {
            null
        }

    private fun hasSyncState(folder: File): Boolean = SYNC_STATE_FILES.any { File(folder, it).isFile }

    /**
     * [decide] on what [folder] holds, then on the marks around it: the note walk
     * and sync both descend, so a folder inside another build's folder is walked
     * (and uploaded) by that build, and one holding another build's folder walks
     * it. Only the ancestors and the direct subfolders are read. Disk reads:
     * never on the main thread.
     */
    fun refusal(ownIdentifier: String, folder: File, isOwnDefault: Boolean): FolderOwnerRefusal? {
        decide(ownIdentifier, markerOf(folder), hasSyncState(folder), isOwnDefault)?.let { return it }
        val ancestors = generateSequence(folder.parentFile) { it.parentFile }
        val children = folder.listFiles(File::isDirectory)?.asSequence().orEmpty()
        return (ancestors + children)
            .firstNotNullOfOrNull { decide(ownIdentifier, markerOf(it), hasSyncState = false, isOwnDefault = false) }
    }

    /**
     * Marks [folder] as this build's once it is open. Never creates the folder:
     * a chosen folder that vanished stays vanished. Written only when the text
     * differs, and best effort: a folder that cannot take the mark is still the
     * user's.
     */
    fun claim(ownIdentifier: String, folder: File): Boolean {
        if (!folder.isDirectory) return false
        val text = "$ownIdentifier\n"
        if (markerOf(folder) == text) return true
        return try {
            File(folder, OWNER_MARKER_FILE).writeText(text)
            true
        } catch (_: IOException) {
            false
        } catch (_: SecurityException) {
            false
        }
    }
}
