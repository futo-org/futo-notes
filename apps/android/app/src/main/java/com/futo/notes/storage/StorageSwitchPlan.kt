package com.futo.notes.storage

import com.futo.notes.localization.LocalizedMessage

/** What a candidate notes folder already holds. */
sealed interface StorageDestination {
    /** Absent, or present with no entries — a whole-vault copy can land here. */
    data object Empty : StorageDestination

    /** Already holds entries, which may belong to an interrupted copy.
     *  [notes] and [folders] count subfolders' too; [notes] is 0 when it holds
     *  only non-note files. */
    data class Occupied(
        val notes: Int,
        val folders: Int,
        val lastModifiedMs: Long,
        val resumableCopy: Boolean = false,
    ) : StorageDestination

    /** Cannot host a vault: not a directory or unreadable. */
    data object Unusable : StorageDestination

    /** Inside, or around, the current notes folder. */
    data object Nested : StorageDestination
}

/**
 * How a requested storage-location change is carried out.
 *
 * A copy lands in an empty folder or resumes from a verified existing copy.
 * Other occupied folders open as they are.
 */
sealed interface StorageSwitchPlan {
    /** Stage or resume a journalled, verified whole-vault copy. */
    data class Migrate(val installedCopy: StorageDestination.Occupied? = null) : StorageSwitchPlan

    /** Point the app at the notes already there. Nothing is copied, merged, or
     *  deleted, so the current folder keeps every note it has — which is why the
     *  user has to be shown both sides before this runs. [isEmpty]: the folder
     *  holds nothing at all. */
    data class OpenExisting(
        val notes: Int,
        val folders: Int,
        val lastModifiedMs: Long,
        val isEmpty: Boolean = false,
    ) : StorageSwitchPlan

    /** The destination cannot hold a vault ([StorageDestination.Unusable]). */
    data object Refuse : StorageSwitchPlan

    /** The destination is inside or around the current notes folder ([StorageDestination.Nested]). */
    data object RefuseNested : StorageSwitchPlan
}

/**
 * [copiesNotes] is false for a move between two Device folders, which opens
 * even an empty folder as it is rather than copying into it. Sync never refuses
 * a change: opening a folder ends sync first ([adoptExistingVault]), and a
 * migration carries the vault's sync state along.
 */
fun storageSwitchPlan(
    destination: StorageDestination,
    copiesNotes: Boolean = true,
): StorageSwitchPlan =
    when {
        destination == StorageDestination.Unusable -> StorageSwitchPlan.Refuse
        destination == StorageDestination.Nested -> StorageSwitchPlan.RefuseNested
        copiesNotes && destination == StorageDestination.Empty -> StorageSwitchPlan.Migrate()
        copiesNotes && destination is StorageDestination.Occupied && destination.resumableCopy ->
            StorageSwitchPlan.Migrate(destination)
        destination is StorageDestination.Occupied ->
            StorageSwitchPlan.OpenExisting(destination.notes, destination.folders, destination.lastModifiedMs)
        else -> StorageSwitchPlan.OpenExisting(notes = 0, folders = 0, lastModifiedMs = 0, isEmpty = true)
    }

/**
 * Whether a copy out of [from] leaves the notes there too. A Device folder keeps
 * them, because other apps can still write it outside FUTO Notes' migration gate;
 * App storage's copy is removed once the destination is verified.
 */
fun copyKeepsSource(from: StorageMode): Boolean = from == StorageMode.DEVICE

/** The red line on a copy's confirmation: where the notes go, and whether the
 *  place they leave ([fromName]) keeps them. */
internal fun storageCopyNotice(from: StorageMode, fromName: String, toName: String): LocalizedMessage =
    if (copyKeepsSource(from)) {
        LocalizedMessage("storage.android.copyKeepsSource", mapOf("folderName" to fromName))
    } else {
        LocalizedMessage("storage.android.copyRemovesSource", mapOf("folderName" to toName))
    }

/**
 * When the notes in [plan]'s folder last changed, for its confirmation: the age
 * is what tells an old backup from a live folder. Null when there are no notes,
 * or the time is unknown or in the future (a clock that cannot be trusted).
 */
fun shownLastChanged(plan: StorageSwitchPlan.OpenExisting, nowMs: Long): Long? =
    plan.lastModifiedMs.takeIf { plan.notes > 0 && it in 1..nowMs }
