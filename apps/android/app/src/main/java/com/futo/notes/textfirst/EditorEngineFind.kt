package com.futo.notes.textfirst

import uniffi.futo_notes_ffi.EditorFindLanding
import uniffi.futo_notes_ffi.EditorFindReport
import uniffi.futo_notes_ffi.EditorSessionException
import uniffi.futo_notes_ffi.EditorUtf16Range
import uniffi.futo_notes_ffi.NativeEditorSession
import uniffi.futo_notes_ffi.editorFindScan

// Find over the note. Matching, stepping, table barriers and rebasing are the
// canonical editor's; this file only lands on a match through the shared display
// selection and hands the view Rust's UTF-16 marks.
// Find never edits source, so it adds no Undo action and no recovery record.

private const val FIND_REFRESH_MS = 150L

/** Editor-thread find bookkeeping; the matches themselves live in the session. */
internal class FindEngineState(refresh: () -> Unit) {
    var open = false
    /** Whether a step has landed on the current match since the query changed, and whether an edit dropped it since. */
    val landing = EditorFindLanding()
    /** The range the last step selected, display UTF-16, while that selection stands: a new query lets it go. */
    var landedOn: Pair<Int, Int>? = null
    var scanning = false
    val refresh = Runnable { refresh() }
    val executor: java.util.concurrent.ExecutorService by lazy { java.util.concurrent.Executors.newSingleThreadExecutor { Thread(it, "futo-find-scan") } }

    fun release(handler: android.os.Handler) {
        handler.removeCallbacks(refresh)
        open = false
        if (!executor.isShutdown) executor.shutdown()
    }
}

/** The result of an explicit find command, then delivered to the sink. Editor thread. */
internal fun EditorEngine.findCommand(done: (FindSnapshot?) -> Unit, block: (NativeEditorSession) -> Pair<EditorFindReport, Boolean>) {
    val posted = handler.post {
        var result: FindSnapshot? = null
        try {
            val s = session
            if (!closed && s != null && storageGate?.isMigrationStarted != true) {
                // Matches and their reveal can lie anywhere in the note.
                finishStreaming()
                val (report, reveal) = block(s)
                find.open = report.open
                result = snapshot(s, reveal)
                ui.post { sink.onFind(result) }
            }
        } catch (e: EditorSessionException) {
            handleFailure(e)
        } finally { ui.post { done(result) } }
    }
    if (!posted) ui.post { done(null) }
}

internal fun EditorEngine.findSetQuery(query: String, done: (FindSnapshot?) -> Unit) = findCommand(done) { s ->
    find.landing.reset()
    // The old match's selection would stay painted (a code block's, a cell's) though the new query has no match there.
    // Let go where it stands, the reader's place kept: a caret revealed there would scroll back to the old match.
    find.landedOn?.let { (start, end) ->
        if (mirror.selStart != start || mirror.selEnd != end) return@let
        applySelectionChange(s.selectUtf16(rev, EditorUtf16Range(start.toULong(), start.toULong())))
        postUpdate(emptyList(), emptyList(), preserveScroll = true)
    }
    find.landedOn = null
    val report = s.findSetQuery(rev, query)
    report to (report.reveal != null)
}

/**
 * The first step lands on the current match; later ones move from it, and after an edit dropped the current match Next
 * goes to the first match at or after it (the engine's FindLanding). Refused during composition.
 */
internal fun EditorEngine.findStep(forward: Boolean, done: (FindSnapshot?) -> Unit) = findCommand(done) { s ->
    val step = s.findStepLanding(rev, find.landing, forward, mirror.overlay != null)
    val landing = step.landing
    if (landing != null) {
        showDisplayRange(mirror.toUtf16(landing.start.toInt()), mirror.toUtf16(landing.end.toInt()))
        find.landedOn = mirror.selStart to mirror.selEnd
    }
    step.report to (landing != null)
}

internal fun EditorEngine.findClose(done: (FindSnapshot?) -> Unit) = findCommand(done) { s ->
    find.landing.reset()
    handler.removeCallbacks(find.refresh)
    s.findClose() to false
}

/** Input only logs edit windows; matches rebase on read and a settled rescan replaces stale ones. */
internal fun EditorEngine.scheduleFindRefresh() {
    if (!find.open || closed) return
    handler.removeCallbacks(find.refresh)
    handler.postDelayed(find.refresh, FIND_REFRESH_MS)
}

internal fun EditorEngine.refreshFind() {
    val s = session ?: return
    if (!find.open || closed || mirror.overlay != null) return
    try {
        val report = s.findReport()
        if (report.stale && !find.scanning) {
            val request = s.findScanRequest()
            if (request != null) {
                find.scanning = true
                find.executor.execute {
                    val result = try { editorFindScan(request) } catch (e: Exception) { null }
                    handler.post {
                        find.scanning = false
                        val live = session
                        if (closed || live == null || result == null) return@post
                        try {
                            if (live.findApplyScan(result) != null && mirror.overlay == null) {
                                val snap = snapshot(live, false)
                                ui.post { sink.onFind(snap) }
                            }
                        } catch (e: EditorSessionException) { handleFailure(e) }
                    }
                }
            }
        }
        val snap = snapshot(s, false)
        ui.post { sink.onFind(snap) }
    } catch (e: EditorSessionException) { handleFailure(e) }
}

/** The find state as paintable UTF-16 marks (Rust `find_snapshot`); highlights wait out a composition. */
private fun EditorEngine.snapshot(s: NativeEditorSession, reveal: Boolean): FindSnapshot {
    val found = s.findSnapshot(rev, mirror.rustMirror, mirror.overlay != null, reveal)
    return FindSnapshot(
        open = found.open, query = found.query, total = found.total.toInt(), current = found.current.toInt(),
        stale = found.stale, matches = found.matches.map { it.start.toInt() to it.end.toInt() },
        reveal = found.reveal?.let { it.start.toInt() to it.end.toInt() },
    )
}
