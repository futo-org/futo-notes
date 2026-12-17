package com.futo.notes.ui

import com.futo.notes.FullResetRefused
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.futo_notes_ffi.NoteException

/** "Nothing was removed" is true only for the check asked before sync is stopped. */
class FullResetFailureTest {
    @Test
    fun aRefusalBeforeAnythingChangedSaysNothingWasRemoved() {
        assertEquals(FullResetFailure.Refused, FullResetFailure.from(FullResetRefused("production install")))
    }

    /** The folder became a production install's after the check: the wipe refused it,
     *  but sync was already disconnected and its password dropped. */
    @Test
    fun aRefusalAtTheWipeIsAPlainFailure() {
        assertEquals(FullResetFailure.Failed, FullResetFailure.from(NoteException.ResetRefused("production install")))
    }
}
