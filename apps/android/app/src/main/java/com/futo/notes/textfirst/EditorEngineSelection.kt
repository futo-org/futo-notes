package com.futo.notes.textfirst

import uniffi.futo_notes_ffi.EditorAffinity
import uniffi.futo_notes_ffi.EditorSelectionChange
import uniffi.futo_notes_ffi.EditorSessionException
import uniffi.futo_notes_ffi.EditorUtf16Range
import uniffi.futo_notes_ffi.EditorViewChange

/** [echo]: updates in flight would overwrite this view selection. [placed]: explicit user placement ends a selected block. */
internal fun EditorEngine.select(start: Int, end: Int, fromView: Boolean, finishTail: Boolean = true, echo: Boolean = false, placed: Boolean = false): Unit {
    val current = session ?: return
    val selectionStart = minOf(start, end).coerceIn(0, mirror.text.length)
    val selectionEnd = maxOf(start, end).coerceIn(0, mirror.text.length)
    if (mirror.overlay != null) {
        selectInComposition(selectionStart, selectionEnd, fromView)
        if (finishTail && mirror.overlay == null && mirror.selEnd > tailStart() && streaming) finishStreaming()
        return
    }
    if (finishTail && selectionEnd > tailStart() && streaming) finishStreaming()
    val selectedBefore = mirror.selectedBlock
    val change = if (placed) {
        current.placeSelection(rev, mirror.byteRange(selectionStart, selectionEnd),
            if (selectionStart == 0) EditorAffinity.FORWARD else EditorAffinity.BACKWARD)
    } else {
        current.selectUtf16(rev, EditorUtf16Range(selectionStart.toULong(), selectionEnd.toULong()))
    }
    applySelectionChange(change)
    if (echo || !fromView || mirror.selStart != selectionStart || mirror.selEnd != selectionEnd || mirror.selectedBlock != selectedBefore) {
        postUpdate(emptyList(), emptyList())
    } else publishSelection()
    scheduleCaretState()
}

internal fun EditorEngine.applySelectionChange(change: EditorSelectionChange, operation: String = "select"): Unit {
    if (change.revision != rev) {
        adoptEngineSelection(operation)
        return
    }
    recordEngineOperation(operation)
    val before = mirror.selStart
    delimiterRowFinishedAt = -1
    mirror.selStart = mirror.toUtf16(change.selection.start.toInt())
    mirror.selEnd = mirror.toUtf16(change.selection.end.toInt())
    mirror.selectedBlock = change.selectedBlock?.let(mirror::toUtf16Range)
    if (writesDelimiterRow && !change.writesDelimiterRow) delimiterRowLeftAt = before
    writesDelimiterRow = change.writesDelimiterRow
}

internal fun EditorEngine.adoptEngineSelection(operation: String, publish: () -> Unit = { postUpdate(emptyList(), emptyList()) }): Unit {
    val current = session ?: return
    var selection = current.currentSelection()
    if (selection.revision != rev) {
        try {
            drainAfterCheckpoint()
        } catch (_: EditorSessionException.StaleRevision) {
            reloadFromEngine()
            return
        }
        selection = current.currentSelection()
        if (selection.revision != rev) {
            reloadFromEngine()
            return
        }
    }
    applySelectionChange(selection, operation)
    publish()
}

internal fun EditorEngine.acceptEngineResult(change: EditorViewChange?, operation: String): Unit {
    if (change == null) {
        adoptEngineSelection(operation)
        return
    }
    accept(change, operation)
}
