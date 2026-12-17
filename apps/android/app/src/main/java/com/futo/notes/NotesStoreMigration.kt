package com.futo.notes

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.StorageDestination
import uniffi.futo_notes_ffi.VaultDestinationState
import uniffi.futo_notes_ffi.VaultMigrationStatus
import uniffi.futo_notes_ffi.VaultMigrationFinalization
import java.io.File

/** Claim exclusive vault access for migration, after any write in progress
 * finishes: an image save includes its later native document insertion. */
suspend fun NotesStore.beginStorageMigrationWhenIdle() =
    storageMigrationGate.beginMigrationWhenIdle()

/** What [to] already holds, so the caller can choose between copying the vault
 *  into it and opening it. Read-only on both folders. */
internal suspend fun NotesStore.inspectVaultDestination(to: File, canResumeCopy: Boolean): StorageDestination =
    withCore {
        val inspection = core.inspectVaultDestination(to.absolutePath)
        when (inspection.state) {
            VaultDestinationState.EMPTY -> StorageDestination.Empty
            VaultDestinationState.OCCUPIED ->
                StorageDestination.Occupied(
                    notes = inspection.notes.toInt(),
                    folders = inspection.folders.toInt(),
                    lastModifiedMs = inspection.lastModifiedMs.toLong(),
                    resumableCopy = canResumeCopy && core.vaultCopyMatches(to.absolutePath),
                )
            VaultDestinationState.UNUSABLE -> StorageDestination.Unusable
            VaultDestinationState.NESTED -> StorageDestination.Nested
        }
    }

/**
 * Checkpoint native editor sessions and hold the vault gate across migration.
 * Existing store operations finish before the copy starts; the Activity
 * blocks new UI input and pauses sync before calling this method.
 */
internal suspend fun NotesStore.migrateVault(
    destination: StorageFolderChoice,
    resumeInstalledCopy: Boolean,
    noBackupFilesDir: File,
): NotesStorage.MigrationOutcome {
    val nativeDrafts = nativeEditorDrafts.values.toList()
    if (!settleNativeTitlesForVaultHandoff(nativeDrafts)) {
        return NotesStorage.MigrationOutcome.Failed(
            "An open editor title could not be saved. The storage mode was not changed.",
        )
    }
    val outcome = withContext(Dispatchers.IO) {
        storageMigrationGate.runMigration {
            if (!checkpointNativeDrafts(nativeDrafts, forMigration = true)) {
                NotesStorage.MigrationOutcome.Failed(
                    "An open editor change could not be saved. The storage mode was not changed.",
                )
            } else {
                val source = File(rootPath)
                CrashReportQueue.settleVaultReports(noBackupFilesDir, source) {
                    CrashReportQueue.promoteVaultReports(noBackupFilesDir, source, core)
                }
                CrashReportQueue.settleVaultReports(noBackupFilesDir, destination.root)
                val staged = core.stageVaultMigration(
                    destination.root.absolutePath, destination.mayCreate, resumeInstalledCopy,
                )
                when (staged.status) {
                    VaultMigrationStatus.MIGRATED ->
                        NotesStorage.MigrationOutcome.Migrated(staged.files.toInt())
                    VaultMigrationStatus.EMPTY_SOURCE ->
                        NotesStorage.MigrationOutcome.EmptySource
                    VaultMigrationStatus.ALREADY_AT_DESTINATION ->
                        NotesStorage.MigrationOutcome.AlreadyAtDestination
                }
            }
        }
    }
    return outcome
}

internal suspend fun NotesStore.flushDraftsForVaultHandoff(
    allowMissingFolderDrafts: Boolean = false,
): Boolean {
    savingReturnedFolderDrafts = allowMissingFolderDrafts
    try {
        val nativeDrafts = nativeEditorDrafts.values.toList()
        if (!settleNativeTitlesForVaultHandoff(nativeDrafts)) return false
        return withContext(Dispatchers.IO) {
            storageMigrationGate.runMigration {
                checkpointNativeDrafts(nativeDrafts, forMigration = true)
            }
        }
    } finally {
        savingReturnedFolderDrafts = false
    }
}

/** Re-open the old root after a migration or preference-commit failure. */
fun NotesStore.resumeAfterStorageMigrationFailure() {
    storageMigrationGate.resume()
}

suspend fun NotesStore.finalizeVaultMigration(
    to: File,
    allowSourceRemoval: Boolean,
    mayCreate: Boolean,
): VaultMigrationFinalization =
    withContext(Dispatchers.IO) {
        storageMigrationGate.runMigration {
            core.finalizeVaultMigration(to.absolutePath, allowSourceRemoval, mayCreate)
        }
    }
