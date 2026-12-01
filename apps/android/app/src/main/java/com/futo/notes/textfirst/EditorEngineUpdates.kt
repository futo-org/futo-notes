package com.futo.notes.textfirst

import android.os.SystemClock
import android.util.Log
import uniffi.futo_notes_ffi.EditorViewChange

/** A source change is applied immediately and in order; rendering never gates later keyboard input. */
internal fun EditorEngine.acceptViewChange(change: EditorViewChange) {
    engineNanos = SystemClock.elapsedRealtimeNanos()
    val shownBefore = tailStart()
    val edits = ArrayList<TextEdit>(2)
    mirror.overlay?.let { overlay ->
        mirror.replace(overlay.start, overlay.start + overlay.marked.length, overlay.original, edits)
        mirror.overlay = null
    }
    // Rust refuses a change made against a revision other than the one the mirror is at.
    val applied = mirror.applyChange(change)
    val start = applied.start.toInt()
    val end = applied.end.toInt()
    if (TextFirstEditText.PROFILE) Log.i(EditorEngine.TAG, "change ${change.previousRevision}->${change.revision}: replace [$start,$end) with ${change.inserted.length} chars; projection ${change.projection.range.end - change.projection.range.start} bytes, ${change.projection.blocks.size} blocks, ${change.projection.runs.size} runs; parsed=${change.parsedSourceBytes}")
    val linesMoved = change.inserted.count { it == '\n' } != mirror.text.subSequence(start, end).count { it == '\n' }
    renderWork.map(TextEdit(start, end, change.inserted))
    mirror.replace(start, end, change.inserted, edits)
    rev = change.revision
    mirror.selStart = applied.selectionStart.toInt()
    mirror.selEnd = applied.selectionEnd.toInt()
    mirror.selectedBlock = change.selectedBlock?.let(mirror::toUtf16Range)
    writesLanguage = change.writesLanguage
    val finishedDelimiterRow = writesDelimiterRow && !change.writesDelimiterRow
    delimiterRowFinishedAt = -1
    writesDelimiterRow = change.writesDelimiterRow
    verify()
    val needsReset = requiresPrefixReset(edits, shownBefore)
    if (needsReset) {
        resetViewProgressively(edits, sourceChanged = true)
    } else {
        // A visible edit changes the shown prefix length, while the unseen
        // suffix remains the same number of characters behind it.
        val shown = tailStart()
        // The projection's and the moved code blocks' ends, converted in one crossing.
        val blocks = if (linesMoved) change.projection.codeBlocks else emptyList()
        val ends = mirror.toUtf16All(listOf(change.projection.range.start, change.projection.range.end) + blocks.flatMap { listOf(it.range.start, it.range.end) })
        var a = ends[0].coerceAtMost(shown)
        var b = ends[1].coerceAtMost(shown)
        // A line added or removed renumbers the code lines under it that the projection did not
        // describe (fenced-code.md): the block's whole range is restyled from the change's entry.
        for (i in blocks.indices) {
            a = minOf(a, ends[2 + 2 * i].coerceAtMost(shown))
            b = maxOf(b, ends[3 + 2 * i].coerceAtMost(shown))
        }
        if (b - a > OpenSlices.NEXT_CHARS * 2) {
            renderWork.dirty(a, b)
            // A restyle leaves the screen where it is; a text edit reveals the caret.
            val from = (if (edits.isEmpty()) screenStart else mirror.selStart - OpenSlices.FIRST_CHARS / 2).coerceIn(a, b)
            val to = (from + OpenSlices.FIRST_CHARS).coerceAtMost(b)
            postUpdate(edits, listOf(planStyleWindow(from, to)), sourceChanged = true, paced = true)
        } else {
            val window = if (blocks.isEmpty() && change.projection.range.end.toInt() <= mirror.toByte(shown)) planStyleWindow(change.projection) else planStyleWindow(a, b)
            postUpdate(edits, listOf(window), sourceChanged = true)
        }
        streamTail()
    }
    // The keystroke that finishes a typed delimiter row puts the caret in the first body cell: it is edited there, as
    // after a tap on that cell (Android's grid shows a cell's caret only in its field).
    if (finishedDelimiterRow && mirror.selStart == mirror.selEnd && mirror.overlay == null) {
        showDisplayRange(mirror.selStart, mirror.selEnd)
        delimiterRowFinishedAt = mirror.selStart
    }
    armSave()
}

/** Debug/test: compare the mirror, and Rust's copy of it, with the engine's display after every change. */
internal fun EditorEngine.verify() {
    if (!verifyMirror) return
    val s = session ?: return
    check(mirror.matches(s.displayText())) { "mirror diverged from engine display at revision $rev" }
}
