package com.futo.notes.textfirst

import android.view.KeyEvent

/** The context-menu actions a keyboard sends that run in order with its other input, as its Ctrl shortcuts do. */
internal val ORDERED_MENU_ACTIONS = setOf(android.R.id.selectAll, android.R.id.cut, android.R.id.copy, android.R.id.paste)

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
