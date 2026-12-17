package com.futo.notes

import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

class RetryMissingNotesFolderTest {
    @Test
    fun aUsableFolderSavesTheEditBeforeRequestingRelaunch(): Unit = runTest {
        val steps = mutableListOf<String>()

        val outcome = retryMissingNotesFolder(
            prepareFolder = { steps += "folder prepared"; true },
            saveEdits = { steps += "edit saved"; true },
        )

        assertEquals(MissingFolderRetryOutcome.Restart, outcome)
        assertEquals(listOf("folder prepared", "edit saved"), steps)
    }

    @Test
    fun aSaveFailureRequestsDiscardConfirmation(): Unit = runTest {
        val outcome = retryMissingNotesFolder(
            prepareFolder = { true },
            saveEdits = { false },
        )

        assertEquals(MissingFolderRetryOutcome.ConfirmDraftDiscard, outcome)
    }

    @Test
    fun aFolderThatIsStillMissingKeepsTheScreen(): Unit = runTest {
        val outcome = retryMissingNotesFolder(
            prepareFolder = { false },
            saveEdits = { error("Tried to save before the folder returned") },
        )

        assertEquals(MissingFolderRetryOutcome.Stay, outcome)
    }
}
