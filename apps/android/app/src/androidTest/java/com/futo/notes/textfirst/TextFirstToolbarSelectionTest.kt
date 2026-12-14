package com.futo.notes.textfirst

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Scaffold
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.ui.components.ClearFocusOnImeDismiss
import com.futo.notes.ui.components.imeTargetVisible
import com.futo.notes.ui.theme.FutoNotesTheme
import com.futo.notes.ui.theme.FutoTheme
import java.io.File
import java.util.UUID
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.futo_notes_ffi.NoteStore

/** Native selection callbacks → engine query → the real keyboard toolbar, including slot recreation. */
class TextFirstToolbarSelectionTest {
    @get:Rule val compose = createAndroidComposeRule<TextFirstToolbarTestActivity>()

    @Test fun selectingFormattedWordsLightsTheirButtonsAfterTheToolbarReopens() = exercise {
        for ((word, key, id) in listOf(
            Triple("bold", "bold", "bold"),
            Triple("italic", "italic", "italic"),
            Triple("strike", "strikethrough", "strikethrough"),
        )) {
            selectInView(word)
            compose.waitUntil(5_000) { id in controller.caret.active }
            assertActive(key)
            reopenToolbar()
            assertActive(key)
        }
        selectInView("plain")
        compose.waitUntil(5_000) { "bold" !in controller.caret.active && "italic" !in controller.caret.active && "strikethrough" !in controller.caret.active }
        assertEquals(emptySet<String>(), controller.caret.active.intersect(setOf("bold", "italic", "strikethrough")))
    }

    @Test fun selectingAnOrderedListLightsItsToolbarButtonAfterReopening() = exercise {
        selectInView("numbered")
        compose.waitUntil(5_000) { "ordered-list" in controller.caret.active }
        assertActive("orderedList")
        reopenToolbar()
        assertActive("orderedList")
    }

    /** Hiding the keyboard for the picker drops the note's focus, which ends a range; every way back to the keyboard puts it back. */
    @Test fun closingTheTablePickerWithoutAddingKeepsTheSelection() = exercise {
        val closes = listOf<Pair<String, () -> Unit>>(
            "Cancel" to { compose.onNodeWithText(localization.localizedText("common.actions.cancel")).performClick() },
            "Table again" to { compose.onNodeWithContentDescription(label("table")).performClick() },
            "Back" to { compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() } },
        )
        for ((how, close) in closes) {
            val (start, end) = selectInView("plain")
            compose.waitUntil(5_000) { readSelection() == start to end }
            compose.onNodeWithContentDescription(label("table")).performScrollTo().performClick()
            compose.onNodeWithText(localization.localizedText("common.actions.cancel")).assertExists()
            // The app's own focus drop, not a stand-in: without it this story is not the one users hit.
            compose.waitUntil(10_000) { !controller.focused }
            close()
            compose.waitUntil(10_000) { compose.onAllNodesWithText(localization.localizedText("common.actions.cancel")).fetchSemanticsNodes().isEmpty() }
            compose.waitUntil(10_000) { controller.focused }
            compose.waitForIdle()
            assertEquals("$how keeps the selection", start to end, readSelection())
        }
        // Add takes the same selection back, and its table replaces it.
        selectInView("plain")
        compose.onNodeWithContentDescription(label("table")).performScrollTo().performClick()
        compose.waitUntil(10_000) { !controller.focused }
        compose.onNodeWithText(localization.localizedText("editor.tablePicker.add")).performClick()
        compose.waitUntil(10_000) {
            var text = ""
            compose.runOnUiThread { text = controller.view.editableText.toString() }
            "plain" !in text && "|" in text
        }
    }

    private inner class Rig(val controller: TextFirstController, val localization: Localization, val accent: Color) {
        fun label(key: String) = localization.localizedText("editor.toolbar.$key")
        fun selectInView(word: String): Pair<Int, Int> {
            var range = 0 to 0
            compose.runOnUiThread {
                val start = controller.view.editableText.toString().indexOf(word).also { check(it >= 0) }
                // Exercise the platform selection listener; hostSelect would bypass the reported path.
                controller.view.setSelection(start, start + word.length)
                range = start to start + word.length
            }
            return range
        }
        fun readSelection(): Pair<Int, Int> {
            var range = 0 to 0
            compose.runOnUiThread { range = controller.view.selectionStart to controller.view.selectionEnd }
            return range
        }
        fun reopenToolbar() {
            compose.onNodeWithContentDescription(label("dismissKeyboard")).performClick()
            compose.waitUntil(10_000) { compose.onAllNodesWithContentDescription(label("bold")).fetchSemanticsNodes().isEmpty() }
            compose.runOnUiThread { controller.view.showKeyboard() }
            compose.waitUntil(10_000) { compose.onAllNodesWithContentDescription(label("bold")).fetchSemanticsNodes().isNotEmpty() }
            // The kept bar shows at once and rides the rising keyboard: its pixels are read once it stands still.
            var last: androidx.compose.ui.geometry.Rect? = null
            compose.waitUntil(10_000) {
                val now = compose.onAllNodesWithContentDescription(label("bold")).fetchSemanticsNodes().first().boundsInWindow
                (now == last).also { last = now; if (!it) Thread.sleep(100) }
            }
        }
        fun assertActive(key: String) {
            val node = compose.onNodeWithContentDescription(label(key))
            node.performScrollTo()
            val pixels = node.captureToImage().toPixelMap()
            var accentPixels = 0
            for (y in 0 until pixels.height) for (x in 0 until pixels.width) {
                val color = pixels[x, y]
                if (kotlin.math.abs(color.red - accent.red) < 0.02f &&
                    kotlin.math.abs(color.green - accent.green) < 0.02f &&
                    kotlin.math.abs(color.blue - accent.blue) < 0.02f) accentPixels++
            }
            assertTrue("$key toolbar icon uses the active accent", accentPixels > 0)
        }
    }

    private fun exercise(check: Rig.() -> Unit) {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val root = File(context.cacheDir, "toolbar-selection-${UUID.randomUUID()}").apply { check(mkdirs()) }
        val store = NoteStore(root.path)
        val localization = Localization.fromGeneratedCatalogs(listOf("en"), "en-US")
        lateinit var controller: TextFirstController
        var accent = Color.Unspecified
        try {
            store.createNote("n", "", "prefix **bold** *italic* ~~strike~~ plain\n\n1. numbered\n2. next\n")
            compose.runOnUiThread { controller = createTextFirstController(compose.activity, { store }, root) }
            compose.setContent {
                FutoNotesTheme(darkTheme = false) {
                    CompositionLocalProvider(LocalLocalization provides localization) {
                        accent = FutoTheme.colors.accent
                        // As MainActivity: the keyboard hiding drops focus (the table picker hides it).
                        ClearFocusOnImeDismiss(imeTargetVisible())
                        Scaffold(containerColor = FutoTheme.colors.surface) { padding ->
                            Column(Modifier.padding(padding).consumeWindowInsets(padding).fillMaxSize().imePadding()) {
                                AndroidView(factory = { controller.view }, modifier = Modifier.weight(1f).fillMaxWidth())
                                TextFirstToolbarSlot(controller, onPickImage = {})
                            }
                        }
                    }
                }
            }
            compose.runOnUiThread { controller.open("n") }
            compose.waitUntil(10_000) { controller.opened }
            val firstFrame = CompletableDeferred<Unit>()
            compose.runOnUiThread {
                controller.view.onRenderFrame = {
                    controller.view.onRenderFrame = null
                    firstFrame.complete(Unit)
                }
                controller.view.invalidate()
            }
            compose.waitUntil(10_000) {
                firstFrame.isCompleted && controller.view.hasWindowFocus() && controller.view.width > 0 && controller.view.height > 0
            }
            compose.runOnUiThread {
                controller.view.isFocusableInTouchMode = true
                controller.view.showKeyboard()
            }
            compose.waitUntil(10_000) { compose.onAllNodesWithContentDescription(localization.localizedText("editor.toolbar.bold")).fetchSemanticsNodes().isNotEmpty() }
            Rig(controller, localization, accent).check()
        } finally {
            runBlocking { controller.discard() }
            compose.runOnUiThread { controller.dispose() }
            store.destroy()
            root.deleteRecursively()
        }
    }
}
