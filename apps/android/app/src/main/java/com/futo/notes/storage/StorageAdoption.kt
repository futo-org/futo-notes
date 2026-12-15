package com.futo.notes.storage

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal sealed interface StorageAdoptionOutcome {
    data object Restart : StorageAdoptionOutcome
    data object ConfirmDraftDiscard : StorageAdoptionOutcome

    data class KeepCurrent(val failure: StorageAdoptionFailure) : StorageAdoptionOutcome
}

internal data class StorageAdoptionSteps(
    val flushDrafts: suspend () -> Boolean,
    val drainSync: suspend () -> Boolean,
    val validateDestination: (mayCreate: Boolean) -> StorageAdoptionFailure?,
    val clearJournal: suspend () -> Boolean,
    val commitPreference: () -> Boolean,
    val endSync: suspend () -> Unit,
)

internal suspend fun adoptExistingVault(
    steps: StorageAdoptionSteps,
    discardUnsavedEdit: Boolean = false,
): StorageAdoptionOutcome {
    if (!discardUnsavedEdit && !steps.flushDrafts()) return StorageAdoptionOutcome.ConfirmDraftDiscard
    if (!steps.drainSync()) {
        return StorageAdoptionOutcome.KeepCurrent(StorageAdoptionFailure.SYNC_END_FAILED)
    }
    val initialFailure = withContext(Dispatchers.IO) { steps.validateDestination(true) }
    if (initialFailure != null) return StorageAdoptionOutcome.KeepCurrent(initialFailure)
    // The journal outranks the preference at startup, even after a completed Device migration.
    if (!steps.clearJournal()) {
        return StorageAdoptionOutcome.KeepCurrent(StorageAdoptionFailure.JOURNAL_CLEAR_FAILED)
    }
    val commitFailure = withContext(Dispatchers.IO) {
        val failure = steps.validateDestination(false)
        if (failure == null && !steps.commitPreference()) StorageAdoptionFailure.PREFERENCE_SAVE_FAILED
        else failure
    }
    if (commitFailure != null) return StorageAdoptionOutcome.KeepCurrent(commitFailure)

    steps.endSync()
    return StorageAdoptionOutcome.Restart
}
