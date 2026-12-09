package com.futo.notes.textfirst

/**
 * A hold with the keyboard up selects the word under it, whatever selection stood (round 3, N2). The platform keeps a
 * standing selection and reopens its handles and menu instead; after a text change that left one (an Undo restoring
 * it, Bold on a held word) it had hidden them, so the hold seemed to bring back an old range. Called just before the
 * platform's long press on a touch outside the selection: the selection ends at the press, and the platform then
 * selects the word there.
 */
internal fun TextFirstEditText.endSelectionUnderHold() {
    // An accessibility long click has no press, and no position of its own: the selection is left to the platform.
    if (!isFocused || !isPressed || selectionStart == selectionEnd) return
    val at = getOffsetForPosition(scroll.downX, scroll.downY)
    // A hold inside the selection is the platform's: it drags the selected text or opens its menu.
    if (at in minOf(selectionStart, selectionEnd)..maxOf(selectionStart, selectionEnd)) return
    renderHold.closeTextMenus()
    setSelection(at)
}

/**
 * A hold inside a selection whose menu is open lifts nothing (round 5): the platform would start a text drag, and its
 * drop cannot be made here (the engine's one-step move is not offered to this editor). True when the hold is that one,
 * handled by leaving the selection and its menu as they stand.
 */
internal fun TextFirstEditText.holdInsideSelectionWithItsMenu(): Boolean {
    if (!isFocused || !isPressed || selectionStart == selectionEnd || !renderHold.hasOpenTextMenu) return false
    val at = getOffsetForPosition(scroll.downX, scroll.downY)
    // Strictly inside: a hold at the selection's edge is on what lies beside it (a list marker, the next word).
    if (at <= minOf(selectionStart, selectionEnd) || at >= maxOf(selectionStart, selectionEnd)) return false
    // The lift that ends the hold is not a tap: the platform would put the caret there (TextFirstEditTextTouch).
    heldInsideSelection = true
    return true
}

/**
 * A hold or a double tap on the right half of an object (a wikilink) finds no word at the object's end, and the platform
 * selects the line break after it: a range for which Android's smart-selection animation finds no box where the object
 * fills its row. Android's text classification then runs on that range, and a tap before it answered made the platform
 * animate the stale range and crash ("Center point is not inside any of the rectangles!", crash #1876). The press was on
 * the object, so it selects the object.
 */
internal fun TextFirstEditText.selectObjectForItsLineBreak() {
    val a = selectionStart
    val b = selectionEnd
    if (a <= 0 || b <= a) return
    val e = editableText ?: return
    val selected = e.subSequence(a, b).toString()
    if (selected != "\n" && selected != "\r\n") return
    val atom = e.getSpans(a - 1, a, TfAtom::class.java).firstOrNull { e.getSpanEnd(it) == a && it !is TfTableDelimiter } ?: return
    setSelection(e.getSpanStart(atom), a)
}
