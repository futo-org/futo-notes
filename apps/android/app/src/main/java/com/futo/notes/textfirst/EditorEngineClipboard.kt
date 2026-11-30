package com.futo.notes.textfirst

internal fun EditorEngine.paste(markdown: String) = command { pasteNow(markdown) }

/** Paste, on this thread. */
internal fun EditorEngine.pasteNow(markdown: String) {
    if (mirror.overlay != null) commitComposition(null)
    keyed = true
    try { session?.pasteMarkdown(rev, mirror.byteRange(mirror.selStart, mirror.selEnd), markdown)?.let(::accept) } finally { keyed = false }
}

/**
 * [deliver] runs on this thread and says whether the clipboard took the text. A cut
 * removes the selection only after it did: the system clipboard refuses a large one.
 */
internal fun EditorEngine.copy(cut: Boolean, deliver: (String) -> Boolean) = command { copyNow(cut, deliver) }

/** Copy or cut, on this thread. */
internal fun EditorEngine.copyNow(cut: Boolean, deliver: (String) -> Boolean) {
    if (mirror.overlay != null) commitComposition(null)
    val s = session ?: return
    // An empty block selected as one object is a collapsed range that is still something to copy.
    if (mirror.selStart == mirror.selEnd && mirror.selectedBlock == null) return
    val range = mirror.byteRange(mirror.selStart, mirror.selEnd)
    if (!deliver(s.copyMarkdown(rev, range)) || !cut) return
    s.cutMarkdown(rev, range).change?.let(::accept)
}

/** Select all, on this thread. */
internal fun EditorEngine.selectAllNow() {
    settleCompositionForSelectAll()
    select(0, mirror.text.length, fromView = false, finishTail = false)
    streamTail(0)
}

/**
 * Select all commits the keyboard's word first: a selection that is exactly the marked text would leave it composing,
 * and Copy, which commits it, would then find a caret. As when a selection leaves the marked text (select), the
 * keyboard restarts, so its old connection cannot commit the word over the selection. [restartKeyboard] false: the
 * keyboard sent this Select all itself; restarting would drop the rest of its batch (a Copy after it), and the
 * committed word and new selection reach it as an ordinary selection update.
 */
internal fun EditorEngine.settleCompositionForSelectAll(restartKeyboard: Boolean = true) {
    if (mirror.overlay == null) return
    commitComposition(null)
    if (restartKeyboard) ui.post { sink.onImeReset() }
}
