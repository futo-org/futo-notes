package com.futo.notes.storage

import com.futo.notes.NativeEditorDraft
import com.futo.notes.settleNativeTitlesForVaultHandoff
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class StorageAdoptionTest {
    private class Recorder {
        val steps = mutableListOf<String>()
        var drainSucceeds = true
        var flushSucceeds = true
        var settleTitles: suspend () -> Boolean = { true }
        var recheckFailure: StorageAdoptionFailure? = null
        var destinationFailure: StorageAdoptionFailure? = null
        var journalClearSucceeds = true
        var commitSucceeds = true

        suspend fun run(discardUnsavedEdit: Boolean = false): StorageAdoptionOutcome = adoptExistingVault(
            StorageAdoptionSteps(
                flushDrafts = { steps += "flush"; settleTitles() && flushSucceeds },
                drainSync = { steps += "drain"; drainSucceeds },
                validateDestination = { mayCreate ->
                    steps += if (mayCreate) "validate" else "recheck"
                    if (mayCreate) destinationFailure else recheckFailure
                },
                clearJournal = { steps += "journal"; journalClearSucceeds },
                commitPreference = { steps += "commit"; commitSucceeds },
                endSync = { steps += "end" },
            ),
            discardUnsavedEdit = discardUnsavedEdit,
        )
    }

    @Test
    fun aClearRunCommitsBeforeEndingSync() = runBlocking {
        val recorder = Recorder()

        assertEquals(StorageAdoptionOutcome.Restart, recorder.run())
        assertEquals(listOf("flush", "drain", "validate", "journal", "recheck", "commit", "end"), recorder.steps)
    }

    @Test
    fun aFailedPreferenceCommitKeepsTheCurrentFolderAndSession() = runBlocking {
        val recorder = Recorder().apply { commitSucceeds = false }

        assertEquals(
            StorageAdoptionOutcome.KeepCurrent(StorageAdoptionFailure.PREFERENCE_SAVE_FAILED),
            recorder.run(),
        )
        assertEquals(listOf("flush", "drain", "validate", "journal", "recheck", "commit"), recorder.steps)
    }

    @Test
    fun anUnusableDestinationKeepsTheCurrentJournalAndSession() = runBlocking {
        val recorder = Recorder().apply { destinationFailure = StorageAdoptionFailure.DESTINATION_UNAVAILABLE }

        assertEquals(
            StorageAdoptionOutcome.KeepCurrent(StorageAdoptionFailure.DESTINATION_UNAVAILABLE),
            recorder.run(),
        )
        assertEquals(listOf("flush", "drain", "validate"), recorder.steps)
    }

    @Test
    fun aFailedJournalRetirementStopsBeforeTouchingThePreference() = runBlocking {
        val recorder = Recorder().apply { journalClearSucceeds = false }

        assertEquals(
            StorageAdoptionOutcome.KeepCurrent(StorageAdoptionFailure.JOURNAL_CLEAR_FAILED),
            recorder.run(),
        )
        assertEquals(listOf("flush", "drain", "validate", "journal"), recorder.steps)
    }

    @Test
    fun aMissingSourceCannotCommitAfterFailedCheckpointWithoutConfirmation(): Unit = runBlocking {
        val recorder = Recorder().apply { flushSucceeds = false }

        assertEquals(StorageAdoptionOutcome.ConfirmDraftDiscard, recorder.run())
        assertEquals(listOf("flush"), recorder.steps)
    }

    @Test
    fun confirmedDiscardCommitsWithoutCheckpointingAgain(): Unit = runBlocking {
        val recorder = Recorder().apply { flushSucceeds = false }

        assertEquals(StorageAdoptionOutcome.ConfirmDraftDiscard, recorder.run())
        assertEquals(StorageAdoptionOutcome.Restart, recorder.run(discardUnsavedEdit = true))
        assertEquals(listOf("flush", "drain", "validate", "journal", "recheck", "commit", "end"), recorder.steps)
    }

    @Test
    fun aDestinationLostBeforeCommitCannotBeOpened() = runBlocking {
        val recorder = Recorder().apply { recheckFailure = StorageAdoptionFailure.DESTINATION_UNAVAILABLE }

        assertEquals(
            StorageAdoptionOutcome.KeepCurrent(StorageAdoptionFailure.DESTINATION_UNAVAILABLE),
            recorder.run(),
        )
        assertEquals(listOf("flush", "drain", "validate", "journal", "recheck"), recorder.steps)
    }

    @Test
    fun syncThatCannotBeDrainedKeepsTheCurrentFolder() = runBlocking {
        val recorder = Recorder().apply { drainSucceeds = false }

        assertEquals(
            StorageAdoptionOutcome.KeepCurrent(StorageAdoptionFailure.SYNC_END_FAILED),
            recorder.run(),
        )
        assertEquals(listOf("flush", "drain"), recorder.steps)
    }
    @Test
    fun aFailedTitleRenameRequiresDiscardEvenWithACleanBody(): Unit = runBlocking {
        var renames = 0
        val draft = NativeEditorDraft(
            checkpoint = { true },
            unsavedNoteId = { null },
            settleTitleForMigration = { renames++; false },
        )
        val recorder = Recorder().apply {
            settleTitles = { settleNativeTitlesForVaultHandoff(listOf(draft)) }
        }

        assertEquals(StorageAdoptionOutcome.ConfirmDraftDiscard, recorder.run())
        assertEquals(listOf("flush"), recorder.steps)
        assertEquals(StorageAdoptionOutcome.Restart, recorder.run(discardUnsavedEdit = true))
        assertEquals(1, renames)
    }
}
