package com.futo.notes.textfirst

import android.os.Bundle
import android.view.accessibility.AccessibilityNodeInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** The view's text never drifts from the engine's; a key typed after drift would crash ("Renderer footprint outside the Editable", #1881). */
class TextFirstViewDriftTest {
    /** A text expander sends the whole note with its snippet in place of its trigger. */
    @Test fun anAccessibilitySetTextLeavesTheNoteUnchanged() = streamingExercise("Thanks ;sig\nsecond line\n") {
        ui {
            val node = controller.view.createAccessibilityNodeInfo()
            assertFalse(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT in node.actionList)
            val text = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, node.text.toString().removeSuffix(TextFirstEditText.END_SENTINEL).replace(";sig", "Best regards")) }
            assertFalse(controller.view.performAccessibilityAction(AccessibilityNodeInfo.ACTION_SET_TEXT, text))
        }
        barrier()
        assertEquals(original, source())
        typeAtTheEnd(original)
    }

    @Test fun aViewThatLostItsTextGetsItBack() = streamingExercise("first line\nsecond line\n") {
        ui {
            val view = controller.view
            view.applying = true
            try { view.editableText.delete(5, view.editableText.length - 1) } finally { view.applying = false }
        }
        typeAtTheEnd(original)
    }

    private fun StreamingRig.typeAtTheEnd(before: String) {
        engine.handler.post {
            engine.select(engine.text.length, engine.text.length, fromView = false)
            engine.imeCommit("y")
        }
        barrier()
        awaitComplete()
        assertEquals(before + "y", source())
        val display = display()
        ui { assertEquals(display + TextFirstEditText.END_SENTINEL, controller.view.text.toString()) }
    }
}
