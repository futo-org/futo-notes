package com.futo.notes.textfirst

/**
 * The view's text is no longer the engine's: it cut itself for a new width (TextFirstEditTextWidth.kt), or an update
 * did not fit it. Updates made against the engine's text are dropped until the engine sends that text again, rendered
 * at once [through] the given offset; the reader comes back to [anchor] as it arrives.
 */
internal fun TextFirstEditText.awaitEngineReset(engine: EditorEngine, anchor: ScrollAnchor?, through: Int) {
    restoring = anchor
    contentComplete = false
    awaitingReset = true
    scheduleRestore()
    engine.resetView(through)
}

/** True when [update] edits text the view does not hold. Such a delta would throw ("Renderer footprint outside the Editable"). */
internal fun TextFirstEditText.isOutsideViewText(update: UiUpdate): Boolean =
    update.reset == null && !fitsShownPrefix(update.edits, length() - TextFirstEditText.END_SENTINEL.length)
