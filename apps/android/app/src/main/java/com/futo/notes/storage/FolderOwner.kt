package com.futo.notes.storage

import java.io.File
import java.io.IOException
import java.nio.file.FileAlreadyExistsException
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.StandardCopyOption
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
 * build that opened it. A production build that opens a dev-marked folder
 * re-marks it as production ([claimAction]), so a dev build refuses it from then
 * on: a production claim wins over a dev mark, never the reverse. A mark that is
 * empty (a crash between creating it and writing it) or names no identifier
 * counts as no mark. Note scan, note list and sync all skip dotfiles,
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

    /** What opening a folder does to its mark. Mirrors Rust `ClaimAction`. */
    enum class ClaimAction { LEAVE, WRITE, REFUSE }

    /**
     * THE claim rule, pinned by `claimCases` in `tests/conformance/folder-owner.json`:
     * [marker] is the mark's text, null when absent. A production claim wins over a
     * dev mark; a dev build never overwrites a production mark.
     */
    fun claimAction(ownIdentifier: String, marker: String?): ClaimAction {
        val owner = marker?.let(::parseMarker)
        return when {
            owner == null -> ClaimAction.WRITE
            isDevIdentifier(owner) == isDevIdentifier(ownIdentifier) -> ClaimAction.LEAVE
            isDevIdentifier(ownIdentifier) -> ClaimAction.REFUSE
            else -> ClaimAction.WRITE
        }
    }

    private fun hasSyncState(folder: File): Boolean = SYNC_STATE_FILES.any { File(folder, it).isFile }

    private fun decideFolder(ownIdentifier: String, folder: File, isOwnDefault: Boolean): FolderOwnerRefusal? =
        when (val marker = readMarker(folder)) {
            Marker.Unsafe -> FolderOwnerRefusal.UNSAFE_MARKER
            // A blank or unparsable mark is no mark: the unmarked-with-sync-state refusal applies.
            is Marker.Text -> decide(
                ownIdentifier,
                marker.text,
                hasSyncState = parseMarker(marker.text) == null && hasSyncState(folder),
                isOwnDefault = isOwnDefault,
            )
            Marker.Absent -> decide(ownIdentifier, null, hasSyncState(folder), isOwnDefault)
        }

    private fun isRealDirectory(file: File): Boolean =
        Files.isDirectory(file.toPath(), LinkOption.NOFOLLOW_LINKS)

    /**
     * Whether a dev build may open [folder], by the marks on it and on every folder
     * the note walk, sync and a Full reset can reach from it: its ancestors and ALL
     * its subfolders. [folder] is resolved first (a path through a symlinked
     * ancestor is judged where it really is); the walk never follows a symlinked
     * subfolder and skips dot-folders. A production build is never refused. When the walk
     * meets several refusals the answer is the most specific and independent of directory
     * order: a production folder wins over any other refusal, which wins over the folder
     * cap; among the rest the first in name order. Disk reads: never on the main thread.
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
        // The first refusal in walk order, unless a production folder turns up: that is the
        // most specific answer, so the result never depends on which of several refused
        // subfolders a directory lists first.
        var refused: FolderOwnerRefusal? = null
        while (pending.isNotEmpty()) {
            val directory = pending.removeLast()
            val children = directory.listFiles()?.sortedBy(File::getName) ?: continue
            for (child in children) {
                if (child.name.startsWith(".") || !isRealDirectory(child)) continue
                visited += 1
                if (visited > MAX_DESCENDANT_FOLDERS) return refused ?: FolderOwnerRefusal.TREE_TOO_LARGE
                val found = decideFolder(ownIdentifier, child, isOwnDefault = false)
                if (found == FolderOwnerRefusal.PRODUCTION_FOLDER) return found
                if (refused == null) refused = found
                pending.addLast(child)
            }
        }
        return refused
    }

    /** How [claimResult] left a folder's mark. */
    sealed interface ClaimResult {
        /** The mark names this build's kind, as it already did or as written now. */
        data object Claimed : ClaimResult

        /** The folder is not (or no longer) a directory: nothing was written, and nothing was created. */
        data object Vanished : ClaimResult

        /** A dev build found a production mark or an unsafe one: open nothing, write nothing. */
        data class Refused(val refusal: FolderOwnerRefusal) : ClaimResult

        /** The mark could not be written. */
        data class WriteFailed(val cause: Exception) : ClaimResult
    }

    /**
     * Marks [folder] as this build's once it is open; null when the build may go
     * on, else why not (a dev build only). Best effort: a mark that cannot be
     * written leaves the folder the user's (see [claimResult] for the strict form).
     */
    fun claim(ownIdentifier: String, folder: File): FolderOwnerRefusal? =
        (claimResult(ownIdentifier, folder) as? ClaimResult.Refused)?.refusal

    /**
     * Marks [folder] as this build's, saying how it went. Never creates the folder:
     * a chosen folder that vanished stays vanished.
     *
     * [claimAction] decides: a dev build never overwrites a production mark, a
     * production build re-marks a folder a dev build marked (its claim wins), a mark
     * of this kind is left alone whatever its exact text, and an absent or blank mark
     * is written. A mark that is a link or not a regular file is never written
     * through: a dev build gets that back as the refusal, a production build, which
     * is never refused, leaves the mark as it found it. The first mark is created
     * exclusively (`CREATE_NEW`, which does not follow a link), so two builds
     * opening an unmarked folder at once cannot both write; a re-mark is written
     * atomically (never a zero-length mark between the old and the new one).
     */
    fun claimResult(ownIdentifier: String, folder: File): ClaimResult {
        if (!folder.isDirectory) return ClaimResult.Vanished
        val ownIsDev = isDevIdentifier(ownIdentifier)
        fun declined(refusal: FolderOwnerRefusal): ClaimResult =
            if (ownIsDev) ClaimResult.Refused(refusal) else ClaimResult.Claimed
        val path = File(folder, OWNER_MARKER_FILE).toPath()
        val text = "$ownIdentifier\n"
        fun rewrite(): ClaimResult = try {
            // The app's own temp-file name (a reset sweeps it), never a note.
            val staged = File(folder, ".sf-wtmp-${System.nanoTime()}-${java.util.concurrent.ThreadLocalRandom.current().nextLong(Long.MAX_VALUE)}").toPath()
            try {
                Files.newOutputStream(staged, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)
                    .use { it.write(text.toByteArray()) }
                Files.move(staged, path, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
            } finally {
                Files.deleteIfExists(staged)
            }
            ClaimResult.Claimed
        } catch (failure: IOException) {
            ClaimResult.WriteFailed(failure)
        } catch (failure: SecurityException) {
            ClaimResult.WriteFailed(failure)
        }
        repeat(CLAIM_ATTEMPTS) { attempt ->
            when (val marker = readMarker(folder)) {
                Marker.Unsafe -> return declined(FolderOwnerRefusal.UNSAFE_MARKER)
                is Marker.Text -> when (claimAction(ownIdentifier, marker.text)) {
                    ClaimAction.LEAVE -> return ClaimResult.Claimed
                    ClaimAction.REFUSE -> return declined(FolderOwnerRefusal.PRODUCTION_FOLDER)
                    // Production taking over a dev mark.
                    ClaimAction.WRITE -> when {
                        parseMarker(marker.text) != null -> return rewrite()
                        // Blank: another build between creating the mark and writing it,
                        // so look again before it is taken for nothing.
                        attempt + 1 < CLAIM_ATTEMPTS -> Thread.sleep(10)
                        else -> return rewrite()
                    }
                }
                Marker.Absent -> try {
                    Files.newOutputStream(path, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)
                        .use { it.write(text.toByteArray()) }
                    return ClaimResult.Claimed
                } catch (_: FileAlreadyExistsException) {
                    // Lost the race: read what the winner wrote.
                } catch (failure: IOException) {
                    return ClaimResult.WriteFailed(failure)
                } catch (failure: SecurityException) {
                    return ClaimResult.WriteFailed(failure)
                }
            }
        }
        return ClaimResult.Claimed
    }

    /** Why [claimAndVerify] did not clear a folder. */
    sealed interface Unverified {
        /** The mark could not be written. */
        data object MarkNotWritten : Unverified

        /** The folder, once marked, is one this build's launch check refuses. */
        data class Refused(val refusal: FolderOwnerRefusal) : Unverified
    }

    /**
     * For a folder just filled by a copy, before the source may go: claims its mark
     * (a failed write fails it) and then asks the exact question every launch and
     * every later open asks, on the populated folder: [refusal], its folder cap
     * included. Null when this build can reopen it. Disk reads and writes: never on
     * the main thread.
     */
    fun claimAndVerify(ownIdentifier: String, folder: File, isOwnDefault: Boolean): Unverified? {
        when (val claimed = claimResult(ownIdentifier, folder)) {
            ClaimResult.Claimed -> Unit
            is ClaimResult.Refused -> return Unverified.Refused(claimed.refusal)
            ClaimResult.Vanished, is ClaimResult.WriteFailed -> return Unverified.MarkNotWritten
        }
        return refusal(ownIdentifier, folder, isOwnDefault)?.let(Unverified::Refused)
    }

    private const val CLAIM_ATTEMPTS = 4
}
