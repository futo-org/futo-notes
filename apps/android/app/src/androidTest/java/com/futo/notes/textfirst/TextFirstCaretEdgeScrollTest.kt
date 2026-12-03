package com.futo.notes.textfirst

import android.graphics.PointF
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Mason (S23, A4): the insertion handle carried to the note's top edge over a photo taller than the edge zone
 * stalled there, the note not scrolling though there was text above. A handle held in an edge zone scrolls the
 * note past whatever is under it, and its caret lands on the stop nearest the finger.
 */
class TextFirstCaretEdgeScrollTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val note = (1..30).joinToString("") { "line $it above\n" } + "\n![tall](tall.png)\n\nafter photo\n" + (1..30).joinToString("\n") { "below $it" }

    /**
     * These are about carrying a handle, not about composition. A keyboard that composes the word at the caret as the
     * caret moves (the emulator's AOSP one does) puts a composition under the dragged handle, and on API 34 its window
     * goes away mid-drag (the next injected move finds no target, "Check failed" in the rig). So the keyboard is asked
     * for no suggestions, and composes nothing, for these.
     */
    private fun BlockDragRig.noSuggestions() = ui { view.inputType = view.inputType or android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS }

    private fun BlockDragRig.noteTop() = ui { IntArray(2).also(view::getLocationOnScreen)[1] + view.style.dp(8f) }

    /** A hold on [word] with the keyboard up selects it; the same finger then carried to the top edge and held there. */
    private fun BlockDragRig.holdThenCarry(word: String, edge: () -> Float): PointF {
        noSuggestions()
        compose.waitUntil(5_000) { ui { view.text!!.getSpans(0, view.length(), TfImage::class.java).first().bitmap != null } }
        ui { view.scrollTo(0, (view.boundaryY(BlockSlot(view.text.toString().indexOf(word), false))!! - view.height * 0.5f).toInt().coerceAtLeast(0)) }
        SystemClock.sleep(300)
        val tap = at(offsetOf(word))
        down(tap); up(tap)
        compose.waitUntil(5_000) { ui { view.isFocused } }
        SystemClock.sleep(1_200)
        val press = at(offsetOf(word))
        down(press); hold(900)
        compose.waitUntil(3_000) { ui { view.selectionStart != view.selectionEnd } }
        moveTo(press, PointF(press.x, edge()), steps = 10)
        repeat(15) { hold(100); moveTo(PointF(press.x, edge()), PointF(press.x, edge()), steps = 1) }
        return PointF(press.x, edge())
    }

    @Test
    fun aHoldDragSelectionHeldAtTheTopEdgeOverATallPhotoScrollsPastIt() = compose.openDragScreen(note, mapOf("tall.png" to png(900, 2400))) {
        val end = holdThenCarry("after") { noteTop() }
        val image = ui { view.text.toString().indexOf("line 30 above") + "line 30 above".length + 1 }
        val word = ui { view.text.toString().indexOf("after photo") + "after".length }
        val (start, stop) = ui { view.selectionStart to view.selectionEnd }
        up(end)
        assertTrue("the selection's start at $start passed above the photo at $image", start in 0 until image)
        assertTrue("the selection at $start..$stop still ends after the held word ($word)", stop >= word)
    }
}
