package com.futo.notes.textfirst

import android.view.KeyEvent

/**
 * The context-menu actions a keyboard sends that run in order with its other input, as its Ctrl shortcuts do: every one
 * that edits the text or the selection. The rest (Replace, Share, Autofill) only open the view's own UI.
 */
internal val ORDERED_MENU_ACTIONS = setOf(
    android.R.id.selectAll, android.R.id.cut, android.R.id.copy, android.R.id.paste, android.R.id.pasteAsPlainText,
    android.R.id.undo, android.R.id.redo,
)

/**
 * The Ctrl shortcuts a keyboard can send the note (FUTO Keyboard's Select all, Copy, Cut, Paste, Undo and Redo keys),
 * as the context-menu id of each, matched on their exact modifiers: Ctrl+Alt+X or Ctrl+Meta+C is none of them.
 */
internal fun imeShortcut(event: KeyEvent): Int? = when {
    event.hasModifiers(KeyEvent.META_CTRL_ON) -> when (event.keyCode) {
        KeyEvent.KEYCODE_A -> android.R.id.selectAll
        KeyEvent.KEYCODE_C -> android.R.id.copy
        KeyEvent.KEYCODE_X -> android.R.id.cut
        KeyEvent.KEYCODE_V -> android.R.id.paste
        KeyEvent.KEYCODE_Z -> android.R.id.undo
        KeyEvent.KEYCODE_Y -> android.R.id.redo
        else -> null
    }
    event.hasModifiers(KeyEvent.META_CTRL_ON or KeyEvent.META_SHIFT_ON) && event.keyCode == KeyEvent.KEYCODE_Z -> android.R.id.redo
    else -> null
}

/**
 * A word the keyboard was composing when its own Select all, in a batch, committed it. That batch's next commit or
 * composition was made before the keyboard saw the selection, so it replaces this word, as in a stock TextView (whose
 * Select all keeps the composing word), not the whole selection. Current only at the same revision and selection.
 */
internal data class SettledWord(val revision: ULong, val selStart: Int, val selEnd: Int, val start: Int, val end: Int)

/**
 * The [SettledWord] of a connection. [armed] is set at the call (the Select all was the batch's last call); the word is
 * captured and taken in the engine's order ([EditorEngine.whenOpen]), so input made while the note opens waits with it.
 */
internal class SelectAllWord(private val engine: EditorEngine) {
    private var word: SettledWord? = null
    var armed = false

    /** The keyboard's Select all ([run]), remembering the word it commits when [inBatch]. */
    fun selectAll(inBatch: Boolean, run: () -> Unit) {
        armed = inBatch
        engine.whenOpen {
            val composing = engine.mirror.overlay?.takeIf { inBatch }?.let { it.start to it.marked }
            run()
            word = composing?.takeIf { (start, w) -> engine.mirror.overlay == null && engine.text.startsWith(w, start) }
                ?.let { (start, w) -> SettledWord(engine.rev, engine.selStart, engine.selEnd, start, start + w.length) }
        }
    }

    /** Whether this call is the one right after the batch's Select all; it is the only one that may [take] its word. */
    fun disarm(): Boolean = armed.also { armed = false }

    /** In engine order: the word, if nothing moved since it was committed. */
    fun take(): SettledWord? = word?.also { word = null }?.takeIf {
        it.revision == engine.rev && it.selStart == engine.selStart && it.selEnd == engine.selEnd && engine.mirror.overlay == null
    }
}
