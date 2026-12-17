package com.futo.notes.storage

import com.futo.notes.localization.LocalizedMessage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Changing storage location and moving notes are separate operations: FUTO Notes
 * copies the vault only into a folder with nothing in it, and opens a folder that
 * already holds files instead of merging into it or deleting it.
 *
 * Before this split, an occupied destination was refused outright — which meant a
 * Device source retained as a backup permanently blocked ever switching back to
 * Device storage, with no in-app way out.
 */
class StorageSwitchPlanTest {
    @Test
    fun anEmptyDestinationIsMigratedInto() {
        assertEquals(
            StorageSwitchPlan.Migrate(),
            storageSwitchPlan(StorageDestination.Empty),
        )
    }

    @Test
    fun onlyAnInterruptedCopyCanResumeAtAnOccupiedDestination() {
        val installed = StorageDestination.Occupied(2, 1, lastModifiedMs = 0)
        val interrupted = installed.copy(resumableCopy = true)

        assertEquals(StorageSwitchPlan.OpenExisting(2, 1, lastModifiedMs = 0), storageSwitchPlan(installed))
        assertEquals(StorageSwitchPlan.Migrate(interrupted), storageSwitchPlan(interrupted))
        assertEquals(
            StorageSwitchPlan.OpenExisting(2, 1, lastModifiedMs = 0),
            storageSwitchPlan(interrupted, copiesNotes = false),
        )
    }

    @Test
    fun anOccupiedDestinationIsOpenedWithWhatItHolds() {
        assertEquals(
            StorageSwitchPlan.OpenExisting(notes = 12, folders = 3, lastModifiedMs = 1_700_000_000_000),
            storageSwitchPlan(StorageDestination.Occupied(notes = 12, folders = 3, lastModifiedMs = 1_700_000_000_000)),
        )
    }

    /** The regression this split exists for: a leftover Device backup must not be
     *  a dead end. */
    @Test
    fun aLeftoverBackupNoLongerBlocksSwitchingBack() {
        val plan = storageSwitchPlan(
            StorageDestination.Occupied(notes = 3, folders = 0, lastModifiedMs = 1_600_000_000_000),
        )
        assertTrue(
            "an occupied destination must be openable, never a refusal",
            plan is StorageSwitchPlan.OpenExisting,
        )
    }

    /** A folder holding only non-note files is still occupied — `stage` refuses any
     *  non-empty destination — so it is opened, honestly reporting no notes. */
    @Test
    fun aDestinationWithFilesButNoNotesIsStillOpenedRatherThanCopiedInto() {
        assertEquals(
            StorageSwitchPlan.OpenExisting(notes = 0, folders = 0, lastModifiedMs = 0),
            storageSwitchPlan(StorageDestination.Occupied(notes = 0, folders = 0, lastModifiedMs = 0)),
        )
    }

    @Test
    fun anUnusableDestinationIsRefused() {
        assertEquals(
            StorageSwitchPlan.Refuse,
            storageSwitchPlan(StorageDestination.Unusable),
        )
    }

    @Test
    fun aDestinationNestedWithTheCurrentFolderIsRefusedAsNested() {
        assertEquals(
            StorageSwitchPlan.RefuseNested,
            storageSwitchPlan(StorageDestination.Nested),
        )
    }

    /** Moving between two Device folders never copies: even an empty folder is
     *  opened as it is, and the old folder keeps its notes. */
    @Test
    fun aFolderSwapOpensAnEmptyFolderInsteadOfCopyingIntoIt() {
        assertEquals(
            StorageSwitchPlan.OpenExisting(notes = 0, folders = 0, lastModifiedMs = 0, isEmpty = true),
            storageSwitchPlan(StorageDestination.Empty, copiesNotes = false),
        )
    }

    @Test
    fun theConfirmationShowsAKnownPastLastChange() {
        val plan = StorageSwitchPlan.OpenExisting(notes = 4, folders = 1, lastModifiedMs = NOW - 3 * DAY_MS)
        assertEquals(NOW - 3 * DAY_MS, shownLastChanged(plan, NOW))
    }

    @Test
    fun theConfirmationOmitsAnUnknownOrFutureLastChange() {
        for (lastModifiedMs in listOf(0L, NOW + 5 * DAY_MS)) {
            val plan = StorageSwitchPlan.OpenExisting(notes = 4, folders = 1, lastModifiedMs = lastModifiedMs)
            assertNull(shownLastChanged(plan, NOW))
        }
    }

    @Test
    fun theConfirmationOmitsTheLastChangeOfAFolderWithNoNotes() {
        val plan = StorageSwitchPlan.OpenExisting(notes = 0, folders = 2, lastModifiedMs = NOW - DAY_MS)
        assertNull(shownLastChanged(plan, NOW))
    }

    private companion object {
        const val NOW = 1_700_000_000_000L
        const val DAY_MS = 24 * 60 * 60 * 1000L
    }

    @Test
    fun onlyADeviceFolderKeepsItsNotesAfterACopy() {
        assertTrue(copyKeepsSource(StorageMode.DEVICE))
        assertEquals(false, copyKeepsSource(StorageMode.APP))
        assertEquals(false, copyKeepsSource(StorageMode.INTERNAL))
    }

    @Test
    fun theCopyNoticeNamesThePlaceThatKeepsOrLosesTheNotes() {
        assertEquals(
            LocalizedMessage("storage.android.copyKeepsSource", mapOf("folderName" to "FUTO Notes")),
            storageCopyNotice(StorageMode.DEVICE, fromName = "FUTO Notes", toName = "App storage"),
        )
        assertEquals(
            LocalizedMessage("storage.android.copyRemovesSource", mapOf("folderName" to "Journal")),
            storageCopyNotice(StorageMode.APP, fromName = "App storage", toName = "Journal"),
        )
    }
}
