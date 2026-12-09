package com.futo.notes.textfirst

import android.util.Log
import uniffi.futo_notes_ffi.EditorSessionException

/** One canonical selection query: Rust names the toolbar ids to light and dim. */
internal fun EditorEngine.refreshCaretState() {
    val s = session ?: return
    try {
        refreshCompletion()
        val highlights = s.toolbarHighlights()
        val state = CaretState(
            active = highlights.active.toSet(),
            // Android's one guard (TextFirstController.block): on a block selected as one object the engine allows
            // the code toggle and would unwrap the block; Mason chose the button disabled there instead (9A).
            disabled = if (mirror.selectedBlock != null) highlights.disabled.toSet() + "code-block" else highlights.disabled.toSet(),
        )
        ui.post { sink.onCaretState(state) }
    } catch (e: EditorSessionException) {
        Log.d("TextFirstEngine", "caret state skipped: $e")
    }
}
