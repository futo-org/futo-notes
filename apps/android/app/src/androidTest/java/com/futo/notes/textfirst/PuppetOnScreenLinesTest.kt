package com.futo.notes.textfirst

import com.futo.notes.puppet.nativeDoc
import com.futo.notes.puppet.onScreenLines
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * `state.editor.onScreen`, the lines the note shows: a swipe that scrolls the editor changes it,
 * so its receipt says so instead of `no change` (pc_e85a27bbefa9). Debug listener code.
 */
class PuppetOnScreenLinesTest {
    @Test fun followsTheScrollAndEndsAtTheLastLine() = textFirstSession((1..80).joinToString("\n") { "line $it" } + "\n") { c ->
        val view = c.view
        withTimeout(5_000) { while (view.layout == null || view.height == 0) delay(20) }
        withContext(Dispatchers.Main) {
            val top = onScreenLines(view)!!
            assertEquals(1, top.getInt("first"))
            val l = view.layout
            view.scrollTo(0, view.totalPaddingTop + l.getLineTop(l.getLineForOffset(view.editableText.indexOf("line 40\n"))))
            assertEquals(40, onScreenLines(view)!!.getInt("first"))
            view.scrollTo(0, view.maxScrollY())
            // The caret placeholder after the last newline is no line of the note.
            assertEquals(80, onScreenLines(view)!!.getInt("last"))
        }
    }

    /** `doc` on Android (pc_17c6d264a89e): each line on screen with its offsets, drawn kind and text. */
    @Test fun docReadsEachLineOnScreenWithItsKind() = textFirstSession("# Title\n\n- [ ] todo\n  - nested\nend") { c ->
        val view = c.view
        withTimeout(5_000) { while (view.layout == null || view.height == 0) delay(20) }
        delay(300)
        withContext(Dispatchers.Main) {
            val doc = nativeDoc(view)
            val lines = doc.getJSONArray("lines").let { a -> (0 until a.length()).map(a::getJSONObject) }
            assertEquals(
                listOf("heading1" to "Title", "paragraph" to "", "task ☐" to "todo", "bullet" to "nested", "paragraph" to "end"),
                lines.map { it.getString("kind") to it.getString("text") },
            )
            assertEquals(1, lines[3].getInt("indent"))
            assertEquals(view.editableText.indexOf("end"), lines[4].getInt("at"))
            // The last line ends at its text, before the caret placeholder that ends the display.
            assertEquals(lines[4].getInt("at") + 3, lines[4].getInt("end"))
        }
    }
}
