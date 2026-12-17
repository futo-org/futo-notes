package com.futo.notes.storage

import android.content.Context
import android.content.SharedPreferences
import com.futo.notes.Prefs
import com.futo.notes.localization.LocalizedMessage

internal enum class StorageRecoveryFailure {
    GENERIC_FAILURE,
    SOURCE_UNAVAILABLE,
    PREFERENCE_SAVE_FAILED,
    JOURNAL_UPDATE_FAILED,
}

internal fun storageRecoveryMessage(failure: StorageRecoveryFailure): LocalizedMessage =
    LocalizedMessage(
        when (failure) {
            StorageRecoveryFailure.GENERIC_FAILURE -> "storage.android.recoveryFailed"
            StorageRecoveryFailure.SOURCE_UNAVAILABLE -> "storage.android.recoverySourceUnavailable"
            StorageRecoveryFailure.PREFERENCE_SAVE_FAILED -> "storage.android.recoverySaveFailed"
            StorageRecoveryFailure.JOURNAL_UPDATE_FAILED -> "storage.android.recoveryRecordFailed"
        },
    )

internal data class StorageStartupRecovery(
    val startup: NotesStorage.Startup?,
    val failure: StorageRecoveryFailure?,
)

/**
 * Resolve an interrupted storage switch entirely off the main thread.
 *
 * FINALIZING selects its verified destination even when interrupted cleanup
 * leaves a removable source behind as a backup. A retained-source record
 * safely rolls back because it was persisted before a Device source that
 * policy forbids deleting was inspected.
 */
internal fun recoverStorageStartup(
    context: Context,
    preferences: SharedPreferences,
    journal: StorageMigrationJournal,
    isDevBuild: Boolean,
): StorageStartupRecovery {
    val pending = journal.read().getOrElse {
        return StorageStartupRecovery(
            startup = null,
            failure = StorageRecoveryFailure.GENERIC_FAILURE,
        )
    }
    val savedMode = preferences.getString(Prefs.STORAGE_MODE, null)
    val effectiveMode = pending?.let { migration ->
        val sourceState =
            NotesStorage.sourceStateForRecovery(context, migration.from, isDevBuild)
        if (migration.phase == StorageMigrationPhase.FINALIZING) {
            when (sourceState) {
                StorageRootState.PRESENT -> Unit
                StorageRootState.UNAVAILABLE ->
                    return StorageStartupRecovery(
                        startup = null,
                        failure = StorageRecoveryFailure.SOURCE_UNAVAILABLE,
                    )
                StorageRootState.ABSENT -> Unit
            }
        }

        val recovery =
            NotesStorage.storageRecoveryDecision(savedMode, migration, sourceState)
        val preferenceReady = recovery.repairPreferenceTo?.let { repair ->
            preferences.edit().putString(Prefs.STORAGE_MODE, repair.name).commit()
        } ?: true
        if (!preferenceReady) {
            return StorageStartupRecovery(
                startup = null,
                failure = StorageRecoveryFailure.PREFERENCE_SAVE_FAILED,
            )
        }

        val journalUpdated = when (migration.phase) {
            StorageMigrationPhase.PREPARED -> Result.success(Unit)
            StorageMigrationPhase.FINALIZING -> {
                if (
                    migration.isSourceRemovalForbidden &&
                    sourceState == StorageRootState.PRESENT
                ) {
                    journal.write(
                        migration.copy(
                            phase = StorageMigrationPhase.PREPARED,
                            isSourceRemovalForbidden = false,
                        )
                    )
                } else {
                    journal.write(
                        migration.copy(
                            phase = StorageMigrationPhase.ACTIVATED,
                            cleanupRequired = sourceState == StorageRootState.PRESENT,
                        )
                    )
                }
            }
            StorageMigrationPhase.ACTIVATED -> {
                if (
                    !migration.cleanupRequired ||
                    sourceState == StorageRootState.ABSENT
                ) {
                    journal.clear()
                } else Result.success(Unit)
            }
        }
        if (journalUpdated.isFailure) {
            return StorageStartupRecovery(
                startup = null,
                failure = StorageRecoveryFailure.JOURNAL_UPDATE_FAILED,
            )
        }
        recovery.activeMode.name
    } ?: savedMode

    return StorageStartupRecovery(
        startup =
            NotesStorage.decideStartup(
                savedMode = effectiveMode,
                internalVaultExists =
                    NotesStorage.looksLikeExistingVault(NotesStorage.internalRoot(context)),
                deviceModeSupported = NotesStorage.deviceModeSupported(),
            ),
        failure = null,
    )
}
