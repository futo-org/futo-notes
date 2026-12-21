package com.futo.notes.textfirst

import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Marking an existing word without editing it preserves the tapped caret when composition finishes.
 * Subsequent typing and deletion use that caret; Rust maps provisional selection changes when composition ends.
 */
class TextFirstMarkedWordCaretTest {
    private val note = "alpha beta gamma"
    /** "alpha be|ta gamma": the user's caret, inside "beta" [6, 10). */
    private val caret = 8

    private suspend fun keyboard(view: TextFirstEditText, calls: (InputConnection) -> Unit): Pair<Int, Int> {
        val connection = view.onCreateInputConnection(EditorInfo())!!
        return suspendCancellableCoroutine { done ->
            connection.handler!!.post {
                done.resumeWith(runCatching {
                    calls(connection)
                    val engine = view.engine!!
                    engine.selStart to engine.selEnd
                })
            }
        }
    }

    private suspend fun placeCaret(c: TextFirstController): Unit {
        c.view.setSelection(caret)
        withTimeout(5_000) { while (keyboard(c.view) {} != caret to caret) delay(20) }
    }

    @Test fun controlTypingAtATappedCaret(): Unit = textFirstSession(note) { c ->
        placeCaret(c)
        keyboard(c.view) { it.commitText("X", 1) }
        assertEquals("alpha beXta gamma", c.sourceText())
    }

    @Test fun aMarkedWordFinishedUnchangedKeepsTheCaret(): Unit = textFirstSession(note) { c ->
        placeCaret(c)
        val after = keyboard(c.view) { it.setComposingRegion(6, 10); it.finishComposingText() }
        keyboard(c.view) { it.commitText("X", 1) }
        assertEquals("caret after finishComposingText; note ${c.sourceText()}", caret to caret, after)
        assertEquals("alpha beXta gamma", c.sourceText())
    }

    @Test fun backspaceWhileAWordIsMarkedDeletesBeforeTheCaret(): Unit = textFirstSession(note) { c ->
        placeCaret(c)
        keyboard(c.view) {
            it.setComposingRegion(6, 10)
            it.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL))
            it.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_DEL))
        }
        assertEquals("alpha bta gamma", c.sourceText())
    }

    @Test fun deleteSurroundingWhileAWordIsMarkedDeletesBeforeTheCaret(): Unit = textFirstSession(note) { c ->
        placeCaret(c)
        keyboard(c.view) { it.setComposingRegion(6, 10); it.deleteSurroundingText(1, 0) }
        assertEquals("alpha bta gamma", c.sourceText())
    }

    @Test fun repeatedComposingTextFinishesAtTheWordEndAndReportsItToTheKeyboard(): Unit = textFirstSession(note) { controller ->
        placeCaret(controller)
        val after = keyboard(controller.view) { connection ->
            connection.setComposingRegion(6, 10)
            connection.setComposingText("beta", 1)
            connection.finishComposingText()
            val extracted = checkNotNull(connection.getExtractedText(null, 0))
            assertEquals(10, extracted.startOffset + extracted.selectionStart)
            assertEquals(10, extracted.startOffset + extracted.selectionEnd)
            assertEquals("alpha beta", connection.getTextBeforeCursor(100, 0).toString())
            assertEquals(" gamma", connection.getTextAfterCursor(100, 0).toString())
        }
        assertEquals(10 to 10, after)
        keyboard(controller.view) { it.commitText("X", 1) }
        assertEquals("alpha betaX gamma", controller.sourceText())
    }

    @Test fun composingTextWithZeroCursorPositionFinishesAtTheMarkedStart(): Unit = textFirstSession("") { controller ->
        val after = keyboard(controller.view) { connection ->
            connection.setComposingText("ab", 1)
            connection.setSelection(0, 0)
            connection.setComposingText("abc", 0)
            assertEquals(0, connection.getExtractedText(null, 0)!!.selectionStart)
            connection.finishComposingText()
        }
        assertEquals(0 to 0, after)
        keyboard(controller.view) { it.commitText("X", 1) }
        assertEquals("Xabc", controller.sourceText())
    }

    @Test fun composingTextWithDefaultCursorPositionFinishesAtTheMarkedEnd(): Unit = textFirstSession("") { controller ->
        val after = keyboard(controller.view) { connection ->
            connection.setComposingText("abc", 1)
            connection.finishComposingText()
        }
        assertEquals(3 to 3, after)
        keyboard(controller.view) { it.commitText("X", 1) }
        assertEquals("abcX", controller.sourceText())
    }

    @Test fun keyboardSelectionInsideOpenCompositionLandsWhereAsked(): Unit = textFirstSession("intro\n") { controller ->
        val after = keyboard(controller.view) { connection ->
            connection.setSelection(0, 0)
            connection.setComposingText("abcdefghijklmnopqrst", 1)
            connection.setSelection(15, 15)
            val extracted = checkNotNull(connection.getExtractedText(null, 0))
            assertEquals(15, extracted.startOffset + extracted.selectionStart)
            assertEquals(15, extracted.startOffset + extracted.selectionEnd)
            assertEquals("abcdefghijklmno", connection.getTextBeforeCursor(100, 0).toString())
            connection.finishComposingText()
        }
        assertEquals(15 to 15, after)
        keyboard(controller.view) { it.commitText("X", 1) }
        assertEquals("abcdefghijklmnoXpqrstintro\n", controller.sourceText())
    }

    @Test fun aSelectionEchoKeepsCandidateUpdatesInOneUndoStep(): Unit = textFirstSession("") { controller ->
        keyboard(controller.view) { connection ->
            connection.setComposingText("か", 1)
            connection.setSelection(1, 1)
            connection.setComposingText("かな", 1)
            connection.finishComposingText()
        }
        assertEquals("かな", controller.sourceText())
        controller.undo()
        assertEquals("", controller.sourceText())
    }

    @Test fun aBatchedMarkedWordCorrectionRestoresTheOriginalCaretOnUndo(): Unit = textFirstSession("alpha teh gamma") { controller ->
        placeCaret(controller)
        keyboard(controller.view) { connection ->
            connection.setComposingRegion(6, 9)
            connection.beginBatchEdit()
            connection.setSelection(6, 9)
            connection.commitText("the", 1)
            connection.endBatchEdit()
        }
        assertEquals("alpha the gamma", controller.sourceText())
        controller.undo()
        assertEquals("alpha teh gamma", controller.sourceText())
        assertEquals(caret to caret, keyboard(controller.view) {})
    }

    @Test fun aViewTapInsideCompositionMapsThroughHiddenMarks(): Unit = textFirstSession("x tail") { controller ->
        keyboard(controller.view) { connection ->
            connection.setSelection(0, 1)
            connection.setComposingText("**abc**", 1)
        }
        val shown = runCatching { withTimeout(5_000) { while ("bc" !in controller.view.text.toString()) delay(20) } }
        check(shown.isSuccess) { "Composition never shown: view=${controller.view.text}" }
        val between = controller.view.text.toString().indexOf("bc")
        check(between > 0) { "No bc in the shown text: view=${controller.view.text}" }
        controller.view.setSelection(between)
        val landed = runCatching { withTimeout(5_000) { while (controller.view.engine!!.mirror.overlay != null) delay(20) } }
        check(landed.isSuccess) {
            val engine = controller.view.engine!!
            "Tap did not end the composition: engine=${engine.selStart}..${engine.selEnd} mirror=${engine.mirror.text} view=${controller.view.text} tappedAt=$between"
        }
        keyboard(controller.view) { it.commitText("X", 1) }
        assertEquals("aXbc tail", controller.view.engine!!.mirror.text.toString())
    }
}
