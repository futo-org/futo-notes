package com.futo.notes.textfirst

import android.os.SystemClock
import android.util.Log
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import com.futo.notes.storage.GateAccess
import uniffi.futo_notes_ffi.EditorSessionException
import uniffi.futo_notes_ffi.EditorUtf16Range
import uniffi.futo_notes_ffi.FlushDraftResult
import uniffi.futo_notes_ffi.NativeEditorSession

/**
 * Wait for ordinary vault I/O off the editor thread. The gate stays held
 * until the attachment is ready; callbacks run only after admission ends.
 * The quick first screens are posted first, so they show while the whole
 * open runs; work posted after open() still runs after the whole open.
 */
internal fun EditorEngine.open(onOpened: (Throwable?) -> Unit) {
    handler.post { showQuickOpen() }
    val gate = storageGate
    if (gate == null) {
        handler.post {
            val error = openAttachment()
            ui.post { onOpened(error) }
        }
        return
    }
    CoroutineScope(Dispatchers.IO).launch {
        var error: Throwable? = null
        try {
            gate.runAccess {
                suspendCoroutine<Unit> { done ->
                    if (!handler.post {
                        error = openAttachment()
                        done.resume(Unit)
                    }) {
                        error = IllegalStateException("The editor was closed before opening")
                        done.resume(Unit)
                    }
                }
            }
        } catch (failure: Throwable) {
            error = failure
        }
        // An open that never ran leaves nothing for waiting input to reach.
        if (error != null) handler.post { if (session == null) awaitingOpen = null }
        ui.post { onOpened(error) }
    }
}

private fun EditorEngine.openAttachment(): Throwable? = try {
    check(!closed) { "The editor is closed" }
    val began = SystemClock.elapsedRealtimeNanos()
    val opened = store().openEditor(noteId)
    Log.i(EditorEngine.TAG, "openEditor ${(SystemClock.elapsedRealtimeNanos() - began) / 1000} us")
    install(opened)
} catch (failure: Throwable) {
    Log.e(EditorEngine.TAG, "open $noteId failed", failure)
    awaitingOpen = null
    failure
}

/**
 * A long note's first screens from a parse of its first bytes alone, shown
 * read-only before the whole open (Rust guarantees they are the same text
 * and styles). Input that arrives meanwhile waits in [EditorEngine.awaitingOpen].
 */
internal fun EditorEngine.showQuickOpen() {
    if (closed || session != null) return
    val began = SystemClock.elapsedRealtimeNanos()
    val quick = try {
        store().run { readForEditor(noteId).use { quickOpenView(it) } }
    } catch (failure: Exception) {
        Log.w(EditorEngine.TAG, "quick open $noteId failed", failure)
        null
    } ?: return
    val display = quick.display
    // A reader returning deep into the note waits for the whole open, which reaches their line.
    if (openThrough > display.length) return
    mirror.reset(display)
    mirror.selStart = 0; mirror.selEnd = 0
    viewEdits.discontinue()
    quickDisplay = display
    postUpdate(reset = display, edits = emptyList(), windows = listOf(quick.spans.toStyleWindow(0, display.length, mirror.text)))
    Log.i(EditorEngine.TAG, "quick open ${display.length} chars in ${(SystemClock.elapsedRealtimeNanos() - began) / 1000} us")
}

/** Take the opened session on the editor thread and hand the view over to it. */
private fun EditorEngine.install(opened: NativeEditorSession): Throwable? = try {
    val began = SystemClock.elapsedRealtimeNanos()
    session = opened
    fast = FastSession.of(opened)
    rev = opened.revision()
    val display = opened.displayText()
    val quick = quickDisplay
    quickDisplay = null
    mirror.reset(display)
    // Rust says whether the quick first screens stand as the start of the whole open, and how long they are.
    val quickLength = quick?.let(mirror::beginsWith)
    // The session keeps a caret out of what cannot hold one (a note's front matter): the view starts where the session
    // has it, or the first command would move it there, a caret move the view then revealed (Mason: a checkbox tap
    // put the note at its top).
    val viewCaret = mirror.selStart to mirror.selEnd
    val requestedCaret = if (quickLength == null) 0 to 0 else viewCaret
    applySelectionChange(opened.selectUtf16(rev, EditorUtf16Range(requestedCaret.first.toULong(), requestedCaret.second.toULong())), "install")
    if (quickLength != null) {
        // A view kept from the quick open still shows the caret the session just moved: it takes the session's now.
        // Not revealed: the reader may be reading the front matter it left (Sol review, batch 1, 9).
        if (viewCaret != (mirror.selStart to mirror.selEnd)) postUpdate(emptyList(), emptyList(), preserveScroll = true)
        // The view already shows these screens with these styles; it keeps
        // them, and its caret, and the rest follows in slices.
        tailLength = display.length - quickLength
        if (streaming) streamAfterUi() else postUpdate(emptyList(), emptyList())
    } else {
        if (quick != null) Log.w(EditorEngine.TAG, "quick open of $noteId differs from its whole open; replacing it")
        viewEdits.discontinue()
        // The first screens now, the rest in slices (EditorEngineStream.kt).
        val shown = mirror.sliceEnd(0, OpenSlices.FIRST_CHARS + openThrough.coerceIn(0, OpenSlices.REACH_BACK_CHARS))
        tailLength = mirror.text.length - shown
        postUpdate(reset = display.substring(0, shown), edits = emptyList(), windows = listOf(planStyleWindow(0, shown)), paced = true)
    }
    Log.i(EditorEngine.TAG, "installed ${display.length} chars in ${(SystemClock.elapsedRealtimeNanos() - began) / 1000} us")
    // Taps, keys and commands made while it opened, in order.
    val waiting = awaitingOpen
    awaitingOpen = null
    waiting?.forEach { it() }
    refreshCaretState()
    null
} catch (failure: Throwable) {
    Log.e(EditorEngine.TAG, "open $noteId failed", failure)
    awaitingOpen = null
    failure
}

/** Ordinary saved-file/language handoffs acquire the same gate as native autosaves. */
internal fun EditorEngine.checkpointForHandoff(done: (Boolean) -> Unit) {
    if (!handler.post {
        var saved = false
        storageAccess { saved = checkpointSession() }
        ui.post { done(saved) }
    }) ui.post { done(false) }
}

/** Migration holds the vault gate while draining accepted IME work on its owner thread. */
internal fun EditorEngine.checkpointForMigration(done: (Boolean) -> Unit) {
    if (!handler.post {
        val saved = checkpointSession(forMigration = true)
        ui.post { done(saved) }
    }) ui.post { done(false) }
}

private fun EditorEngine.checkpointSession(forMigration: Boolean = false): Boolean {
    val session = session ?: return true
    if (closed) return true
    return try {
        if (mirror.overlay != null) commitComposition(null)
        val onSaved: (FlushDraftResult) -> Unit = { result ->
            drainAfterCheckpoint()
            val id = session.noteId()
            ui.post { sink.onCheckpoint(result, id) }
        }
        if (forMigration) {
            checkpointMigrationDraft(session, storageGate?.canSaveEditorDraft() != false, onSaved)
        } else {
            onSaved(session.checkpoint())
            true
        }
    } catch (e: EditorSessionException) {
        handleFailure(e)
        false
    } finally {
        drainAfterCheckpoint()
    }
}

internal fun EditorEngine.storageAccess(block: () -> Unit): GateAccess =
    storageGate?.tryRunAccess(block) ?: run { block(); GateAccess.RAN }

/** `checkpoint` when [force], else `saveIfDue`; null when nothing was written or it failed. */
internal fun EditorEngine.save(force: Boolean, external: Boolean = false): FlushDraftResult? {
    if (external) reconcilePending = true
    var result: FlushDraftResult? = null
    val access = storageAccess { result = saveUnderGate(force, reconcilePending) }
    if (access != GateAccess.RAN && !closed) {
        handler.removeCallbacks(saveRunnable)
        saveArmed = true
        // Ordinary work (a sync cycle) clears quickly; migration holds until it resolves.
        handler.postDelayed(saveRunnable, if (access == GateAccess.BUSY) EditorEngine.GATE_BUSY_RETRY_MS else 500)
    }
    return result
}

private fun EditorEngine.saveUnderGate(force: Boolean, external: Boolean): FlushDraftResult? {
    val s = session ?: return null
    return try {
        val result = when {
            external -> s.checkpoint()
            force -> if (s.saveDelay() == null) null else s.checkpoint()
            else -> s.saveIfDue()
        } ?: return null
        reconcilePending = false
        // Publish coordinated source/selection before marking this revision saved.
        drainAfterCheckpoint()
        val id = s.noteId()
        ui.post { sink.onCheckpoint(result, id) }
        result
    } catch (e: EditorSessionException) {
        handleFailure(e)
        null
    } finally {
        // A checkpoint can settle composition before a later write fails.
        drainAfterCheckpoint()
        // A failed save reschedules itself in the Store; follow it.
        armSave()
    }
}

internal fun EditorEngine.drainAfterCheckpoint() {
    val s = session ?: return
    val changes = s.takeCoordinatedChanges()
    // Rust already stands at the last change: an earlier one's caret is checked only once the batch has landed.
    for ((index, change) in changes.withIndex()) {
        if (change.previousRevision != rev) {
            Log.w(EditorEngine.TAG, "coordinated change ${change.previousRevision}->${change.revision} at $rev; reloading view")
            reloadFromEngine()
            return
        }
        selectionCheckDeferred = index < changes.size - 1
        try { accept(change, "coordinatedChanges") } finally { selectionCheckDeferred = false }
    }
    // A checkpoint may settle unchanged marked text without queuing a view change.
    if (mirror.overlay != null && s.composition() == null) commitComposition(null)
}

/**
 * The rest of the note streams the way an open's does: the next slice comes
 * one UI round trip and a gap after the open completes, never at once.
 */
private fun EditorEngine.streamAfterUi() {
    val generation = renderWork.generation
    renderWork.awaitingUi = true
    ui.post {
        handler.post {
            if (!closed && renderWork.generation == generation) {
                renderWork.awaitingUi = false
                streamTail()
            }
        }
    }
}

/** Own-action changes (a relink after rename) the Store queued for this session. */
internal fun EditorEngine.drainCoordinatedChanges() = command { drainAfterCheckpoint() }

/**
 * Save the draft as Markdown now, ahead of the debounce (on pause). [done]
 * runs on the UI thread with the result, or null when nothing was unsaved
 * or the save failed (reported through the sink).
 */
internal fun EditorEngine.checkpoint(done: ((FlushDraftResult?) -> Unit)? = null) = handler.post {
    val result = if (closed || session == null) null else save(force = true)
    if (done != null) ui.post { done(result) }
}

/** Sync already applied its authoritative mutation, including attachment identity.
 * Reconcile on the input thread, after accepted typing, without replacing the session. */
internal fun EditorEngine.reconcileExternalChanges(done: () -> Unit) = handler.post {
    if (!closed && session != null) {
        val id = session!!.noteId()
        ui.post { sink.onAttachmentId(id) }
        save(force = true, external = true)
    }
    ui.post(done)
}

/** The current exact source, for the screen's rename/draft paths. */
internal fun EditorEngine.sourceText(done: (String?) -> Unit) = handler.post {
    val source = try { session?.sourceText() } catch (e: EditorSessionException) { null }
    ui.post { done(source) }
}
