package com.futo.notes.textfirst

import java.time.Duration
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.futo_notes_ffi.EditorSessionException
import uniffi.futo_notes_ffi.FlushDraftResult
import uniffi.futo_notes_ffi.NativeEditorSession
import uniffi.futo_notes_ffi.NoHandle

class CheckpointMigrationDraftTest {
    private class UnavailableSession(private val dirty: Boolean) : NativeEditorSession(NoHandle) {
        var checkpoints = 0

        override fun saveDelay(): Duration? = if (dirty) Duration.ZERO else null

        override fun checkpoint(): FlushDraftResult {
            checkpoints++
            throw EditorSessionException.VaultRootMissing()
        }
    }

    @Test
    fun aCleanSessionDoesNotWriteToAMissingVault(): Unit {
        val session = UnavailableSession(dirty = false)

        assertTrue(checkpointMigrationDraft(session, canWrite = false) { error("No save to publish") })
        assertEquals(0, session.checkpoints)
    }

    @Test
    fun aDirtySessionReportsTheWriteFailure(): Unit {
        val session = UnavailableSession(dirty = true)
        val result = runCatching {
            checkpointMigrationDraft(session, canWrite = true) { error("No save to publish") }
        }

        assertTrue(result.exceptionOrNull() is EditorSessionException.VaultRootMissing)
        assertEquals(1, session.checkpoints)
    }
}
