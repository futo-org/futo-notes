package com.futo.notes.textfirst

import uniffi.futo_notes_ffi.FlushDraftResult
import uniffi.futo_notes_ffi.NativeEditorSession

internal fun checkpointMigrationDraft(
    session: NativeEditorSession,
    canWrite: Boolean,
    onSaved: (FlushDraftResult) -> Unit,
): Boolean {
    if (session.saveDelay() == null) return true
    if (!canWrite) return false
    onSaved(session.checkpoint())
    return true
}
