package com.futo.notes.textfirst

import android.content.ClipData
import android.content.ClipboardManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * interpretation-and-input.md: a keyboard's commit with no composition open that holds a line break between other text
 * (a keyboard's clipboard chip or panel, feedback #109) is pasted as the Paste menu pastes it; a one-line commit, or
 * one whose line breaks only lead or end it, still lands as typed.
 */
class TextFirstKeyboardClipboardTest {
    private suspend fun caret(c: TextFirstController, before: String) {
        withContext(Dispatchers.Main) { c.view.isFocusableInTouchMode = true; c.view.requestFocus() }
        withTimeout(5_000) { while (c.view.layout == null) delay(20) }
        c.select(c.view.editableText.indexOf(before))
        c.sourceText()
    }

    private suspend fun committed(raw: String, before: String, text: String): String {
        var saved = ""
        textFirstSession(raw) { c ->
            caret(c, before)
            textFirstIme(c) { commitText(text, 1) }
            withTimeout(5_000) { while (c.sourceText() == raw) delay(20) }
            saved = c.sourceText().orEmpty()
        }
        return saved
    }

    private suspend fun pasted(raw: String, before: String, text: String): String {
        var saved = ""
        textFirstSession(raw) { c ->
            caret(c, before)
            withContext(Dispatchers.Main) {
                c.view.context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("t", text))
                c.view.onTextContextMenuItem(android.R.id.paste)
            }
            withTimeout(5_000) { while (c.sourceText() == raw) delay(20) }
            saved = c.sourceText().orEmpty()
        }
        return saved
    }

    private fun bothLand(raw: String, before: String, text: String, expected: String) = kotlinx.coroutines.runBlocking {
        assertEquals("Paste menu", expected, pasted(raw, before, text))
        assertEquals("keyboard commit", expected, committed(raw, before, text))
    }

    @Test fun aMultiLineCommitIntoAListItemSplitsItAsPasteDoes() =
        bothLand("- abcd", "cd", "- x\n- y", "- ab\n- x\n- y\n- cd")

    @Test fun aMultiLineCommitInsideBoldClosesAndReopensItAsPasteDoes() =
        bothLand("**abcd**", "cd", "x\ny", "**abx**\n**ycd**")

    @Test fun aCopiedListItemWithItsNextMarkerPastesAsPasteDoes() = kotlinx.coroutines.runBlocking {
        assertEquals(pasted("- abcd", "cd", "- x\n- "), committed("- abcd", "cd", "- x\n- "))
    }

    @Test fun aOneLineCommitStillLandsAsTyped() = kotlinx.coroutines.runBlocking {
        assertEquals("ab# Tcd", committed("abcd", "cd", "# T"))
    }

    @Test fun aCommitWhoseLineBreakEndsItStaysTypedWithItsBreak() = kotlinx.coroutines.runBlocking {
        assertEquals("abword\ncd", committed("abcd", "cd", "word\n"))
    }
}
