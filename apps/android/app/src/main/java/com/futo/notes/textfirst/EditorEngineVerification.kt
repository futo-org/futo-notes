package com.futo.notes.textfirst

internal fun EditorEngine.recordEngineOperation(operation: String): Unit {
    if (verifySelection) lastOperation = operation
}

internal fun EditorEngine.verifyEngineSelection(): Unit {
    if (!verifySelection || selectionCheckDeferred || mirror.overlay != null) return
    val current = session ?: return
    val selection = current.currentSelection()
    if (selection.revision != rev) return
    val engineStart = mirror.toUtf16(selection.selection.start.toInt())
    val engineEnd = mirror.toUtf16(selection.selection.end.toInt())
    val engineBlock = selection.selectedBlock?.let(mirror::toUtf16Range)
    if (mirror.selStart != engineStart || mirror.selEnd != engineEnd || mirror.selectedBlock != engineBlock) {
        throw IllegalStateException("Caret diverged from engine: mirror=${mirror.selStart}..${mirror.selEnd} block=${mirror.selectedBlock}; engine=$engineStart..$engineEnd block=$engineBlock; revision=$rev engineRevision=${selection.revision}; lastOperation=$lastOperation")
    }
}

internal fun EditorEngine.verify(): Unit {
    if (!verifyMirror || selectionCheckDeferred || mirror.overlay != null) return
    val current = session ?: return
    val display = current.displayText()
    if (current.revision() != rev) return
    check(mirror.matches(display)) { "mirror diverged from engine display at revision $rev" }
}
