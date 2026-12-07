package com.futo.notes.textfirst

import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Mason, 2026-11-17: "I can click 'between' lines and the caret will land on the end of the line. This is
 * unacceptable ... this goes for code blocks and anywhere else." A tap anywhere in a row, its top pixel rows,
 * middle and bottom pixel rows, puts the caret at the tapped column of that row, for every kind of line.
 */
class TextFirstTapRowTest {
    private val note = "A paragraph long enough to wrap onto a second row on a phone screen, and then some more words.\n" +
        "# A heading\n" +
        "- a list item\n" +
        "> a quote line\n" +
        "```js\n" +
        "const a = 1\n" +
        "const longer = \"a code line long enough to wrap onto a second visual row here\"\n" +
        "```\n" +
        "after"

    /** Mason, 2026-11-17 (P329): the caret in code is as tall as the caret in body text. */
    @androidx.test.filters.SdkSuppress(minSdkVersion = 29)
    @Test fun theCaretInCodeIsAsTallAsInBodyText() = textFirstSession(note) { c ->
        val view = c.view
        view.isFocusableInTouchMode = true
        view.requestFocus()
        withTimeout(5_000) { while (view.layout == null) delay(20) }
        suspend fun caretHeightAt(offset: Int): Int {
            view.setSelection(offset)
            view.invalidate()
            delay(300)
            return (view.textCursorDrawable as android.graphics.drawable.DrawableWrapper).drawable!!.bounds.height()
        }
        val body = caretHeightAt(view.editableText.indexOf("paragraph"))
        val code = caretHeightAt(view.editableText.indexOf("a = 1"))
        assertEquals("caret in code vs body", body.toFloat(), code.toFloat(), 1f)
    }
}
