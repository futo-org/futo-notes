package com.futo.notes

import uniffi.futo_notes_ffi.NoteSnapshot
import uniffi.futo_notes_ffi.SyncSummary

/**
 * What a fresh disk scan found changed against the note list, in the report
 * shape a sync cycle produces, so another app's edits, adds and deletes reach
 * the list and the open editor through the one projection a peer's change
 * takes (#188). Every change counts as a peer's: none came from this app.
 *
 * A note whose modified time differs is updated; one gone from the scan is deleted. A folder-only difference reports no
 * ids, which still projects the engine's folder list. An outside edit that
 * keeps the modified time is not seen: hashing every note on each return costs
 * too much on a large vault. Null when nothing changed.
 */
internal fun buildRescanSummary(
    known: List<NoteItem>,
    knownFolders: List<String>,
    scan: NoteSnapshot,
): SyncSummary? {
    val knownModified = known.associate { it.id to it.modifiedMs }
    val scanned = scan.notes
    val scannedIds = scanned.mapTo(HashSet()) { it.id }
    val updatedIds = scanned.filter { knownModified[it.id] != it.modifiedMs }.map { it.id }
    val deletedIds = known.map { it.id }.filterNot { it in scannedIds }
    val foldersChanged = knownFolders.toSet() != scan.folders.toSet()
    if (updatedIds.isEmpty() && deletedIds.isEmpty() && !foldersChanged) return null
    return SyncSummary(
        uploaded = 0u,
        downloaded = 0u,
        deleted = deletedIds.size.toUInt(),
        conflicts = 0u,
        localWritesApplied = (updatedIds.size + deletedIds.size).toUInt(),
        failures = emptyList(),
        failureMessage = null,
        updatedIds = updatedIds,
        deletedIds = deletedIds,
        peerUpdatedIds = updatedIds,
        peerDeletedIds = deletedIds,
        renamed = emptyList(),
        writeRefusal = null,
    )
}
