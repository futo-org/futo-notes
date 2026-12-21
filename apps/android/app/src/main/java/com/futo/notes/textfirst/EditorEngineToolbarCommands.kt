package com.futo.notes.textfirst

import uniffi.futo_notes_ffi.EditorBlockCommand
import uniffi.futo_notes_ffi.EditorInlineFormat
import uniffi.futo_notes_ffi.EditorUtf16Range

// The toolbar's and the shortcut keys' commands, queued in order behind typing (ToolbarCommandQueue).

internal fun EditorEngine.toggleFormat(format: EditorInlineFormat) = toolbarCommands.post {
    acceptCompositionResult(session?.toggleFormat(rev, format), "toggleFormat")
}

/** A toolbar tap: a caret inside a word or at its start formats the whole word. */
internal fun EditorEngine.toggleToolbarFormat(format: EditorInlineFormat) = toolbarCommands.post {
    acceptCompositionResult(session?.toggleToolbarFormat(rev, format), "toggleToolbarFormat")
}

internal fun EditorEngine.blockCommand(command: EditorBlockCommand) = toolbarCommands.post {
    if (mirror.overlay != null) commitComposition(null)
    val change = session?.blockCommandUtf16(rev, EditorUtf16Range(mirror.selStart.toULong(), mirror.selEnd.toULong()), command)
    acceptEngineResult(change, "blockCommand")
    if (change == null) return@post
    // A new table puts the caret in its header's first cell: it is edited there, as after a tap on that cell.
    if (command is EditorBlockCommand.Table) openCellAtSelection()
}

/** [onNoChange] hears, on the UI thread, that there was nothing to undo. */
internal fun EditorEngine.undo(onNoChange: () -> Unit = {}) = toolbarCommands.post { undoNow(onNoChange) }

internal fun EditorEngine.redo(onNoChange: () -> Unit = {}) = toolbarCommands.post { redoNow(onNoChange) }

/** Undo, on this thread. */
internal fun EditorEngine.undoNow(onNoChange: () -> Unit = {}) {
    if (mirror.overlay != null) commitComposition(null)
    val change = session?.undo(rev)
    if (change != null) acceptHistoryChange(change) else {
        adoptEngineSelection("undo")
        ui.post(onNoChange)
    }
}

/** Redo, on this thread. */
internal fun EditorEngine.redoNow(onNoChange: () -> Unit = {}) {
    if (mirror.overlay != null) commitComposition(null)
    val change = session?.redo(rev)
    if (change != null) acceptHistoryChange(change) else {
        adoptEngineSelection("redo")
        ui.post(onNoChange)
    }
}
