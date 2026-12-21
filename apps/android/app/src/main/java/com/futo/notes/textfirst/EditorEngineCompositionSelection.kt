package com.futo.notes.textfirst

import uniffi.futo_notes_ffi.EditorUtf16Range

internal fun EditorEngine.selectInComposition(start: Int, end: Int, fromView: Boolean): Unit {
    val current = session ?: return
    val overlay = mirror.overlay ?: return
    val endsComposition = fromView || start < overlay.start || end > overlay.start + overlay.marked.length
    if (!endsComposition && start == mirror.selStart && end == mirror.selEnd) return
    current.selectInCompositionUtf16(rev, EditorUtf16Range(start.toULong(), end.toULong()))
    mirror.selStart = start
    mirror.selEnd = end
    if (endsComposition) {
        commitComposition(null)
        ui.post { sink.onImeReset() }
        return
    }
    postUpdate(emptyList(), emptyList())
}
