package com.futo.notes.storage

import java.io.File
import java.io.IOException
import java.nio.file.FileAlreadyExistsException
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.StandardOpenOption

/** Why a dev build must not open a notes folder. Mirrors Rust `OwnerRefusal`. */
enum class FolderOwnerRefusal {
    /** The mark, or one on the way (an ancestor, a subfolder at any depth), names a production install. */
    PRODUCTION_FOLDER,

    /** No mark, but sync state: possibly a production folder from an older build. Also read in ancestors and subfolders. */
    UNMARKED_SYNCED_FOLDER,

    /** More than [FolderOwner.MAX_DESCENDANT_FOLDERS] subfolders: not provably free of a production folder. */
    TREE_TOO_LARGE,

    /** The mark is a link, not a regular file, or unreadable: it cannot be trusted or written through. */
    UNSAFE_MARKER,
}

/**
 * Which kind of build owns a notes folder, so a dev build never opens a
 * production install's: Rust `futo_notes_core::files::folder_owner`, the same
 * rule, pinned by `tests/conformance/folder-owner.json`.
 *
 * Separate apps cannot read each other's preferences, so the folder carries the
 * mark: a hidden file, [OWNER_MARKER_FILE], holding the applicationId of the
 * build that first opened it. Note scan, note list and sync all skip dotfiles,
 * so it is never a note and never uploaded. Only a dev build is ever refused: a
 * production install locked out of its own user's folder protects nothing, so it
 * opens every folder (and leaves another kind's mark as it found it). A folder
 * with no mark is the user's unless a dev build would open it, or sit around or
 * inside one, with sync state in it (a production folder from before marks): the
 * dev build declines it, except its own default folder.
 */
object FolderOwner {
    const val OWNER_MARKER_FILE = ".futo-notes-owner"

    /** The most subfolders [refusal] reads below a folder before a dev build declines it. */
    const val MAX_DESCENDANT_FOLDERS = 1000

    private val SYNC_STATE_FILES = listOf(".e2ee-state.json", ".app-state.json", ".e2ee-ancestry.json")

    fun isDevIdentifier(identifier: String): Boolean = identifier.endsWith(".dev")

    /** The identifier a mark's text names: its first non-blank line, trimmed. */
    fun parseMarker(text: String): String? =
        text.lineSequence().map(String::trim).firstOrNull(String::isNotEmpty)

    /** THE rule. [marker] is the mark's text, null when absent; the other two matter only without a mark. A production build is never refused. */
    fun decide(
        ownIdentifier: String,
        marker: String?,
        hasSyncState: Boolean,
        isOwnDefault: Boolean,
    ): FolderOwnerRefusal? {
        if (!isDevIdentifier(ownIdentifier)) return null
        val owner = marker?.let(::parseMarker)
        return when {
            owner != null && isDevIdentifier(owner) -> null
            owner != null -> FolderOwnerRefusal.PRODUCTION_FOLDER
            hasSyncState && !isOwnDefault -> FolderOwnerRefusal.UNMARKED_SYNCED_FOLDER
            else -> null
        }
    }

    /** What a folder's mark file is, looked at without following a link. */
    private sealed interface Marker {
        data object Absent : Marker
        data class Text(val text: String) : Marker
        data object Unsafe : Marker
    }

    private fun readMarker(folder: File): Marker {
        val path = File(folder, OWNER_MARKER_FILE).toPath()
        return try {
            when {
                !Files.exists(path, LinkOption.NOFOLLOW_LINKS) -> Marker.Absent
                Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS) -> Marker.Text(path.toFile().readText())
                else -> Marker.Unsafe
            }
        } catch (_: IOException) {
            Marker.Unsafe
        } catch (_: SecurityException) {
            Marker.Unsafe
        }
    }

    private fun hasSyncState(folder: File): Boolean = SYNC_STATE_FILES.any { File(folder, it).isFile }

    private fun decideFolder(ownIdentifier: String, folder: File, isOwnDefault: Boolean): FolderOwnerRefusal? =
        when (val marker = readMarker(folder)) {
            Marker.Unsafe -> FolderOwnerRefusal.UNSAFE_MARKER
            is Marker.Text -> decide(ownIdentifier, marker.text, hasSyncState = false, isOwnDefault = isOwnDefault)
            Marker.Absent -> decide(ownIdentifier, null, hasSyncState(folder), isOwnDefault)
        }

    private fun isRealDirectory(file: File): Boolean =
        Files.isDirectory(file.toPath(), LinkOption.NOFOLLOW_LINKS)

    /**
     * Whether a dev build may open [folder], by the marks on it and on every folder
     * the note walk, sync and a Full reset can reach from it: its ancestors and ALL
     * its subfolders. [folder] is resolved first (a path through a symlinked
     * ancestor is judged where it really is); the walk never follows a symlinked
     * subfolder and skips dot-folders. A production build is never refused. Disk
     * reads: never on the main thread.
     */
    fun refusal(ownIdentifier: String, folder: File, isOwnDefault: Boolean): FolderOwnerRefusal? {
        if (!isDevIdentifier(ownIdentifier)) return null
        val resolved = try {
            folder.canonicalFile
        } catch (_: IOException) {
            folder.absoluteFile
        }
        decideFolder(ownIdentifier, resolved, isOwnDefault)?.let { return it }
        generateSequence(resolved.parentFile) { it.parentFile }
            .firstNotNullOfOrNull { decideFolder(ownIdentifier, it, isOwnDefault = false) }
            ?.let { return it }
        val pending = ArrayDeque(listOf(resolved))
        var visited = 0
        while (pending.isNotEmpty()) {
            val directory = pending.removeLast()
            val children = directory.listFiles() ?: continue
            for (child in children) {
                if (child.name.startsWith(".") || !isRealDirectory(child)) continue
                visited += 1
                if (visited > MAX_DESCENDANT_FOLDERS) return FolderOwnerRefusal.TREE_TOO_LARGE
                decideFolder(ownIdentifier, child, isOwnDefault = false)?.let { return it }
                pending.addLast(child)
            }
        }
        return null
    }

    /**
     * Marks [folder] as this build's once it is open; null when the build may go
     * on. Never creates the folder: a chosen folder that vanished stays vanished.
     *
     * A mark naming the other kind of build is never overwritten, and a mark that
     * is a link or not a regular file is never written through: a dev build gets
     * those back as the refusal (open nothing), a production build, which is never
     * refused, leaves the mark as it found it. The first mark is created
     * exclusively (`CREATE_NEW`, which does not follow a link), so two builds
     * opening an unmarked folder at once cannot both write. A mark of this kind is
     * left alone whatever its exact text. A mark that cannot be written is best
     * effort: the folder is still the user's.
     */
    fun claim(ownIdentifier: String, folder: File): FolderOwnerRefusal? {
        if (!folder.isDirectory) return null
        val ownIsDev = isDevIdentifier(ownIdentifier)
        fun declined(refusal: FolderOwnerRefusal) = if (ownIsDev) refusal else null
        val path = File(folder, OWNER_MARKER_FILE).toPath()
        val text = "$ownIdentifier\n"
        repeat(CLAIM_ATTEMPTS) { attempt ->
            when (val marker = readMarker(folder)) {
                Marker.Unsafe -> return declined(FolderOwnerRefusal.UNSAFE_MARKER)
                is Marker.Text -> {
                    val owner = parseMarker(marker.text)
                    when {
                        owner != null && isDevIdentifier(owner) == ownIsDev -> return null
                        owner != null -> return declined(FolderOwnerRefusal.PRODUCTION_FOLDER)
                        // Blank: another build between creating the mark and writing it.
                        attempt + 1 < CLAIM_ATTEMPTS -> Thread.sleep(10)
                        else -> return writeBestEffort { path.toFile().writeText(text) }
                    }
                }
                Marker.Absent -> try {
                    return writeBestEffort {
                        Files.newOutputStream(path, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)
                            .use { it.write(text.toByteArray()) }
                    }
                } catch (_: FileAlreadyExistsException) {
                    // Lost the race: read what the winner wrote.
                }
            }
        }
        return null
    }

    private const val CLAIM_ATTEMPTS = 4

    /** Runs [write]; a failure to write is best effort (null), but losing a create race propagates. */
    private inline fun writeBestEffort(write: () -> Unit): FolderOwnerRefusal? {
        try {
            write()
        } catch (lost: FileAlreadyExistsException) {
            throw lost
        } catch (_: IOException) {
            // Best effort.
        } catch (_: SecurityException) {
            // Best effort.
        }
        return null
    }
}
