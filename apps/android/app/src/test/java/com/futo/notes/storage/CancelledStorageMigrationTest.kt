package com.futo.notes.storage

import org.junit.Assert.assertEquals
import org.junit.Test

/** A storage switch cancelled by its activity's destruction keeps the source
 *  only while nothing has committed; from FINALIZING on, the app restarts so
 *  startup recovery finishes the handoff. */
class CancelledStorageMigrationTest {
    private fun record(phase: StorageMigrationPhase) = PendingStorageMigration(
        from = StorageMode.APP,
        to = StorageMode.DEVICE,
        phase = phase,
        cleanupRequired = false,
    )

    @Test
    fun beforeFinalizingTheSourceIsKept() {
        assertEquals(CancelledMigrationAction.KEEP_SOURCE, cancelledStorageMigrationAction(Result.success(null)))
        assertEquals(
            CancelledMigrationAction.KEEP_SOURCE,
            cancelledStorageMigrationAction(Result.success(record(StorageMigrationPhase.PREPARED))),
        )
    }

    @Test
    fun fromFinalizingOnTheAppRestarts() {
        for (phase in listOf(StorageMigrationPhase.FINALIZING, StorageMigrationPhase.ACTIVATED)) {
            assertEquals(
                CancelledMigrationAction.RESTART,
                cancelledStorageMigrationAction(Result.success(record(phase))),
            )
        }
    }

    @Test
    fun anUnreadableJournalIsLeftToStartupRecovery() {
        assertEquals(
            CancelledMigrationAction.RESTART,
            cancelledStorageMigrationAction(Result.failure(java.io.IOException("unreadable"))),
        )
    }
}
