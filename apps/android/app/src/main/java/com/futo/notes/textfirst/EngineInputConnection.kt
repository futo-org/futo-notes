package com.futo.notes.textfirst

import android.os.Bundle
import android.os.Handler
import android.text.TextUtils
import android.view.KeyEvent
import android.view.inputmethod.CompletionInfo
import android.view.inputmethod.CorrectionInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputContentInfo
import uniffi.futo_notes_ffi.EditorParagraphKey

/**
 * The keyboard's connection, dispatched on the editor thread through
 * [getHandler] (the same arrangement Chromium's threaded input uses). Reads
 * come from the engine's display mirror, which already holds every accepted
 * change and the marked text; writes go to the engine, which applies them to
 * the mirror before the view ever sees them, so nothing the keyboard sends can
 * run ahead of the engine's acceptance.
 *
 * Methods that need the view (context-menu actions, hardware-style key events
 * that move the caret) are forwarded to the UI thread through [view]; a Ctrl
 * shortcut runs here, through [ViewSide.keyboardShortcut], in input order.
 */
internal open class EngineInputConnection(
    protected val engine: EditorEngine,
    private val view: ViewSide,
    private val cell: Boolean = false,
) : InputConnection {
    interface ViewSide {
        fun contextMenuAction(id: Int)
        fun navigationKey(event: KeyEvent)
        /** A keyboard's Ctrl shortcut ([imeShortcut]'s menu id), run on the editor thread before its next input. */
        fun keyboardShortcut(engine: EditorEngine, id: Int)
        fun imageContent(info: InputContentInfo, flags: Int): Boolean

        /** The image or code block a tap selected as one object, while that is still the whole selection. */
        val selectedObject: Pair<Int, Int>? get() = null
        /** The native clipped range, for rejecting only its stale IME echo. */
        val renderedSelection: Long get() = Long.MIN_VALUE
    }

    private var batch = 0
    /**
     * A keyboard's collapse of a range, held until its next call shows whether it deletes the range. [keep]: an object
     * (an image, a code block) selected as one; if no deletion follows, the object stays selected instead of the caret
     * moving to [at]. [deleted]: inside a batch the delete is held, since a commit that follows replaces the object (one
     * Undo step); a batch that ends without one was a Backspace.
     */
    private data class Collapse(
        val seq: Int, val revision: ULong, val start: Int, val end: Int, val at: Int,
        val keep: Boolean = false, val deleted: Boolean = false,
    )
    private var collapse: Collapse? = null
    private data class Replacement(val seq: Int, val revision: ULong, val caret: Int, val start: Int, val end: Int)
    private var replacement: Replacement? = null
    private var settled: SettledWord? = null

    private fun takeSettledWord(): SettledWord? = settled?.also { settled = null }?.takeIf {
        it.revision == engine.rev && it.selStart == engine.selStart && it.selEnd == engine.selEnd && engine.mirror.overlay == null
    }

    private fun current(pending: Replacement): Boolean = pending.seq == engine.seq && pending.revision == engine.rev &&
        pending.caret == engine.selStart && pending.caret == engine.selEnd && engine.mirror.overlay == null

    private fun resetIme() { engine.ui.post { engine.sink.onImeReset() } }

    /** Gboard (in a batch) and FUTO Keyboard (not) delete a selection as a collapse to its end, then a delete backwards. */
    private fun selectedDeletion(before: Int, after: Int, codePoints: Boolean = false): Boolean {
        val pending = collapse ?: return false
        val unchanged = pending.revision == engine.rev && pending.start == engine.selStart && pending.end == engine.selEnd
        val length = if (unchanged && codePoints) Character.codePointCount(engine.text, pending.start, pending.end)
            else pending.end - pending.start
        val backwards = pending.at == pending.end && before == length && after == 0
        val forwards = pending.at == pending.start && before == 0 && after == length
        if (!unchanged || (!backwards && !forwards)) return false
        if (pending.keep && batch > 0) {
            collapse = pending.copy(deleted = true, at = if (backwards) pending.end else pending.start)
            return true
        }
        collapse = null
        engine.key(if (backwards) EditorParagraphKey.BACKSPACE else EditorParagraphKey.DELETE)
        return true
    }

    private fun flushSelection() {
        settled = null
        replacement?.let { pending ->
            replacement = null
            if (current(pending)) engine.selectFromView(pending.seq, pending.start, pending.end, force = true)
            else resetIme()
        }
        collapse?.let { if (it.keep) collapse = null else flushCollapse() }
    }

    /** Reads flush an ordinary collapse; an object's waits for the write that follows. */
    private fun flushCollapse() {
        val pending = collapse ?: return
        if (pending.keep) return
        collapse = null
        engine.selectFromView(pending.seq, pending.at, pending.at, force = true)
    }
    // A cell's keyboard reads only its window: a caret the engine holds outside it reads as its nearest edge.
    private val selectionStart: Int get() = (replacement?.takeIf(::current)?.start ?: engine.selStart).let { if (cell) it.coerceIn(low, high) else it }
    private val selectionEnd: Int get() = (replacement?.takeIf(::current)?.end ?: engine.selEnd).let { if (cell) it.coerceIn(low, high) else it }
    private val low: Int get() = if (cell) engine.cellRange?.first ?: engine.selStart else 0
    private val high: Int get() = if (cell) engine.cellRange?.last ?: engine.selEnd else engine.text.length

    /** Debug: every keyboard call, with the caret it saw, under `TextFirstIme`. */
    private fun trace(call: String) {
        if (com.futo.notes.BuildConfig.DEBUG) {
            android.util.Log.d("TextFirstIme", "$call sel=${engine.selStart}..${engine.selEnd} length=${engine.text.length}")
        }
    }

    override fun getHandler(): Handler = engine.handler

    override fun getTextBeforeCursor(n: Int, flags: Int): CharSequence {
        flushCollapse()
        require(n >= 0)
        trace("getTextBeforeCursor(" + "n=" + n + ")")
        val text = engine.text
        val end = selectionStart.coerceIn(0, text.length)
        return imeTextBefore(text, end, low, n)
    }

    override fun getTextAfterCursor(n: Int, flags: Int): CharSequence {
        flushCollapse()
        require(n >= 0)
        val text = engine.text
        val start = selectionEnd.coerceIn(0, text.length)
        return imeTextAfter(text, start, high, n)
    }

    override fun getSelectedText(flags: Int): CharSequence? {
        flushCollapse()
        val text = engine.text
        if (selectionStart == selectionEnd) return null
        if (selectionEnd - selectionStart > IME_SELECTED_CHARS) return null
        return text.substring(selectionStart.coerceIn(0, text.length), selectionEnd.coerceIn(0, text.length))
    }

    override fun getCursorCapsMode(reqModes: Int): Int {
        flushCollapse()
        return if (cell) TextUtils.getCapsMode(engine.text.subSequence(low, high), (selectionStart - low).coerceIn(0, high - low), reqModes)
        else noteCapsMode(engine.text, selectionStart, reqModes)
    }

    override fun getExtractedText(request: ExtractedTextRequest?, flags: Int): ExtractedText? {
        flushCollapse()
        // Never parcel a whole giant selection or pretend it is collapsed.
        val context = contextWindow(IME_CONTEXT_CHARS, IME_CONTEXT_CHARS) ?: return null
        return ExtractedText().apply {
            this.text = context.text
            startOffset = context.start
            partialStartOffset = -1
            partialEndOffset = -1
            selectionStart = context.selectionStart
            selectionEnd = context.selectionEnd
        }
    }

    protected fun contextWindow(before: Int, after: Int): ImeContextWindow? {
        flushCollapse()
        return ImeContextWindow.capture(engine.text, selectionStart, selectionEnd, low, high, before, after)
    }

    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
        if (cell && !engine.editingCell) return true
        if (selectedDeletion(beforeLength, afterLength)) return true
        flushSelection()
        if (beforeLength > 0 && afterLength == 0 && takesBackFinishedDelimiterRow()) {
            engine.key(EditorParagraphKey.BACKSPACE)
            return true
        }
        trace("deleteSurroundingText(" + "beforeLength=" + beforeLength + " " + "afterLength=" + afterLength + ")")
        engine.imeDeleteSurrounding(minOf(beforeLength, engine.selStart - low), minOf(afterLength, high - engine.selEnd))
        return true
    }

    override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean {
        if (cell && !engine.editingCell) return true
        if (selectedDeletion(beforeLength, afterLength, codePoints = true)) return true
        flushSelection()
        trace("deleteSurroundingTextInCodePoints(" + "beforeLength=" + beforeLength + " " + "afterLength=" + afterLength + ")")
        val text = engine.text
        var before = 0
        var at = engine.selStart
        repeat(beforeLength) {
            if (at <= low) return@repeat
            val step = if (at >= 2 && Character.isLowSurrogate(text[at - 1]) && Character.isHighSurrogate(text[at - 2])) 2 else 1
            at -= step; before += step
        }
        var after = 0
        at = engine.selEnd
        repeat(afterLength) {
            if (at >= high) return@repeat
            val step = if (at + 1 < text.length && Character.isHighSurrogate(text[at]) && Character.isLowSurrogate(text[at + 1])) 2 else 1
            at += step; after += step
        }
        engine.imeDeleteSurrounding(before, after)
        return true
    }

    override fun setComposingText(text: CharSequence, newCursorPosition: Int): Boolean {
        val word = takeSettledWord()
        flushSelection()
        if (cell && !engine.editingCell) return true
        if (word != null) engine.imeSetComposingRegion(word.start, word.end)
        trace("setComposingText(" + "textLength=" + text.length + " " + "newCursorPosition=" + newCursorPosition + ")")
        engine.imeSetComposing(text.toString())
        return true
    }

    override fun setComposingRegion(start: Int, end: Int): Boolean {
        flushSelection()
        if (cell && !engine.editingCell) return true
        trace("setComposingRegion(" + "start=" + start + " " + "end=" + end + ")")
        engine.imeSetComposingRegion((low + start).coerceIn(low, high), (low + end).coerceIn(low, high))
        return true
    }

    override fun finishComposingText(): Boolean {
        // FUTO Keyboard finishes composing between an object's collapse and its delete; with nothing composing it is not a write.
        if (collapse?.keep != true || engine.mirror.overlay != null) flushSelection()
        trace("finishComposingText(" + "" + ")")
        engine.imeFinishComposing()
        return true
    }

    override fun commitText(text: CharSequence, newCursorPosition: Int): Boolean {
        takeSettledWord()?.let { word ->
            flushSelection()
            if (!cell || engine.editingCell) engine.imeReplace(word.start, word.end, text.toString())
            return true
        }
        val pending = replacement
        if (pending != null && (!current(pending) || (cell && !engine.editingCell))) {
            replacement = null
            resetIme()
            return true
        }
        if (pending != null && text.toString() != "\n") {
            replacement = null
            trace("commitText(" + "textLength=" + text.length + " " + "newCursorPosition=" + newCursorPosition + ")")
            engine.imeReplace(pending.start, pending.end, text.toString())
            return true
        }
        flushSelection()
        if (cell && !engine.editingCell) return true
        trace("commitText(" + "textLength=" + text.length + " " + "newCursorPosition=" + newCursorPosition + ")")
        engine.imeCommit(text.toString())
        return true
    }

    override fun commitCompletion(text: CompletionInfo): Boolean {
        flushSelection()
        if (cell && !engine.editingCell) return true
        text.text?.let { engine.imeCommit(it.toString()) }
        return true
    }

    override fun commitCorrection(correctionInfo: CorrectionInfo?): Boolean = true

    override fun setSelection(start: Int, end: Int): Boolean {
        val from = (low + start).coerceIn(low, high)
        val to = (low + end).coerceIn(low, high)
        // The IME may echo the range it just read. Keep it provisional; a
        // stale pending range still fails the generation checks at commit/end.
        replacement?.let { if (it.start == minOf(from, to) && it.end == maxOf(from, to)) return true }
        flushSelection()
        if (cell && !engine.editingCell) return true
        trace("setSelection(" + "start=" + start + " " + "end=" + end + ")")
        if (!cell) {
            val requested = (start.toLong() shl 32) or (end.toLong() and 0xffffffffL)
            val logical = (engine.selStart.toLong() shl 32) or (engine.selEnd.toLong() and 0xffffffffL)
            if (requested == view.renderedSelection && requested != logical) return true
        }
        // Enter on a selection makes the keyboard collapse it and delete the
        // selected text first. A selected image or code block takes Enter as an
        // object (the engine acts after it), so that collapse is not passed on.
        // Gboard temporarily selects the corrected text inside a batch. Keep
        // the user's opening caret in the engine until the paired commit; all
        // other writes and selection-only batches flush it as normal selection.
        // Reads observe this range without making it the history opening range.
        if (batch > 0 && from != to && engine.selStart == engine.selEnd && engine.mirror.overlay == null) {
            replacement = Replacement(engine.seq, engine.rev, engine.selStart, minOf(from, to), maxOf(from, to))
            return true
        }
        if (start == end) {
            val selected = if (cell) null else view.selectedObject ?: engine.mirror.selectedBlock
            if (selected != null && selected.first == engine.selStart && selected.second == engine.selEnd && (from == selected.first || from == selected.second)) {
                collapse = Collapse(engine.seq, engine.rev, engine.selStart, engine.selEnd, from, keep = true)
                return true
            }
            if (batch > 0 && engine.mirror.overlay == null && engine.selStart != engine.selEnd &&
                (from == engine.selStart || from == engine.selEnd)) {
                collapse = Collapse(engine.seq, engine.rev, engine.selStart, engine.selEnd, from)
                return true
            }
        }
        engine.imeSetSelection(from, to)
        return true
    }

    override fun performEditorAction(editorAction: Int): Boolean {
        flushSelection()
        trace("performEditorAction(" + "editorAction=" + editorAction + ")")
        engine.key(EditorParagraphKey.ENTER) // in a cell, Enter is the table's key: the cell below, a new row on the last
        return true
    }

    override fun performContextMenuAction(id: Int): Boolean {
        flushSelection()
        if (id in ORDERED_MENU_ACTIONS) keyboardShortcut(id) else view.contextMenuAction(id)
        return true
    }

    private fun keyboardShortcut(id: Int) {
        val composing = engine.mirror.overlay?.takeIf { id == android.R.id.selectAll && batch > 0 }?.let { it.start to it.marked }
        view.keyboardShortcut(engine, id)
        settled = composing?.takeIf { (start, word) -> engine.mirror.overlay == null && engine.text.startsWith(word, start) }
            ?.let { (start, word) -> SettledWord(engine.rev, engine.selStart, engine.selEnd, start, start + word.length) }
    }

    override fun beginBatchEdit(): Boolean { batch += 1; return true }
    override fun endBatchEdit(): Boolean {
        batch = maxOf(0, batch - 1)
        // An object's held delete that no commit followed in its batch was the keyboard's Backspace (or Delete).
        val held = collapse?.takeIf { batch == 0 && it.keep && it.deleted }
        if (held != null) {
            collapse = null
            engine.key(if (held.at == held.end) EditorParagraphKey.BACKSPACE else EditorParagraphKey.DELETE)
        }
        if (batch == 0) flushSelection()
        return batch > 0
    }

    /**
     * A Backspace in the cell straight after the keystroke that finished a typed delimiter row is the note's Backspace
     * key, which takes that keystroke back (tables.md); the cell's own delete stops at the cell's start.
     */
    private fun takesBackFinishedDelimiterRow(): Boolean =
        cell && engine.selStart == engine.selEnd && engine.selStart == engine.delimiterRowFinishedAt

    override fun sendKeyEvent(event: KeyEvent): Boolean {
        val word = settled.takeIf { event.action == KeyEvent.ACTION_UP } // a key-up keeps it
        flushSelection()
        settled = word
        if (cell && !engine.editingCell) return true
        trace("sendKeyEvent(" + "event.action=" + event.action + " " + "event.keyCode=" + event.keyCode + ")")
        if (event.keyCode == KeyEvent.KEYCODE_SHIFT_LEFT || event.keyCode == KeyEvent.KEYCODE_SHIFT_RIGHT) {
            view.navigationKey(event)
            return true
        }
        if (event.action != KeyEvent.ACTION_DOWN) return true
        if (cell && event.keyCode == KeyEvent.KEYCODE_DEL && engine.selStart == low && engine.selEnd == low && !takesBackFinishedDelimiterRow()) return true
        if (cell && event.keyCode == KeyEvent.KEYCODE_FORWARD_DEL && engine.selStart == high && engine.selEnd == high) return true
        when (event.keyCode) {
            KeyEvent.KEYCODE_DEL -> engine.key(EditorParagraphKey.BACKSPACE)
            KeyEvent.KEYCODE_FORWARD_DEL -> engine.key(EditorParagraphKey.DELETE)
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER ->
                engine.key(if (event.isShiftPressed) EditorParagraphKey.SHIFT_ENTER else EditorParagraphKey.ENTER)
            KeyEvent.KEYCODE_TAB -> engine.key(if (event.isShiftPressed) EditorParagraphKey.SHIFT_TAB else EditorParagraphKey.TAB)
            KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_UP,
            KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_MOVE_HOME, KeyEvent.KEYCODE_MOVE_END,
            KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN -> view.navigationKey(event)
            else -> {
                // A Ctrl or Meta chord is never a character: the note's shortcut, or nothing.
                if (event.isCtrlPressed || event.isMetaPressed) { imeShortcut(event)?.let(::keyboardShortcut); return true }
                val char = event.unicodeChar
                if (char != 0) engine.imeCommit(String(Character.toChars(char)))
            }
        }
        return true
    }

    override fun clearMetaKeyStates(states: Int): Boolean = true
    override fun reportFullscreenMode(enabled: Boolean): Boolean = true
    override fun performPrivateCommand(action: String?, data: Bundle?): Boolean = false
    override fun requestCursorUpdates(cursorUpdateMode: Int): Boolean = false
    override fun closeConnection() { flushSelection(); engine.imeFinishComposing() }
    override fun commitContent(inputContentInfo: InputContentInfo, flags: Int, opts: Bundle?): Boolean = view.imageContent(inputContentInfo, flags)

}
