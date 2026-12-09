package com.futo.notes.textfirst

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import com.futo.notes.localization.Localization
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** The actual note window owns the editable field's location, gestures and keyboard lifetime. */
class TextFirstTableSceneTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun aTableCellFieldSharesTheNoteWindowAndStaysOverItsCell() = compose.withTextFirstScreen(
        "Intro\n" + "above\n".repeat(30) + "\n| Name | Owner | More |\n| --- | --- | --- |\n| one | two | three |\n|  |  | tail |\n\nAfter " + "words ".repeat(20) + "\n",
        nativeTheme = tableSceneTheme,
    ) { view, _ ->
        val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
        compose.runOnUiThread {
            val header = view.text.toString().indexOf("Name")
            view.revealRange(header, header)
        }
        compose.waitForIdle()
        val before = readOnMainThread { view.text.toString() }
        scene.tap(scene.pointAt("Name", 0))
        compose.waitUntil(10_000) {
            compose.onAllNodes(isDialog()).fetchSemanticsNodes().isNotEmpty() || scene.field() != null
        }
        assertTrue("a table cell is edited in place in the note, not in a dialog",
            compose.onAllNodes(isDialog()).fetchSemanticsNodes().isEmpty())
        compose.waitUntil(10_000) { scene.field()?.let { it.isLaidOut && it.width > 0 && it.height > 0 && it.isFocused } == true }
        scene.assertPlacement("Name")
        val originalField = checkNotNull(scene.field())
        fun cellKey(expected: String, column: Int, shift: Boolean = false, code: Int = android.view.KeyEvent.KEYCODE_TAB) {
            val connection = scene.connection()
            connection.handler!!.post {
                val down = android.view.KeyEvent(0, 0, android.view.KeyEvent.ACTION_DOWN, code, 0,
                    if (shift) android.view.KeyEvent.META_SHIFT_ON else 0)
                connection.sendKeyEvent(down)
                connection.sendKeyEvent(android.view.KeyEvent.changeAction(down, android.view.KeyEvent.ACTION_UP))
            }
            compose.waitUntil(10_000) { scene.field()?.let { it.text.toString() == expected && it.placementTarget(view)?.column == column } == true }
            compose.waitForIdle()
            compose.runOnUiThread {
                assertSame("navigation retains the focused field", originalField, scene.fieldInWindow())
            }
            scene.assertPlacement(expected)
        }
        cellKey("Owner", 1)
        cellKey("More", 2)
        compose.waitUntil(10_000) { scene.keyboardVisible() && scene.keyboardIdle() }
        var withKeyboard = 0
        compose.runOnUiThread {
            withKeyboard = view.height
            originalField.context.getSystemService(android.view.inputmethod.InputMethodManager::class.java)
                .hideSoftInputFromWindow(originalField.windowToken, 0)
        }
        compose.waitUntil(10_000) { view.height > withKeyboard && scene.keyboardIdle() }
        compose.runOnUiThread {
            val line = view.layout.getLineForOffset(view.text.toString().indexOf("Name"))
            view.scrollTo(0, view.layout.getLineBottom(line) + view.totalPaddingTop - view.height + 8)
            assertFalse("system keyboard dismissal clears native focus", originalField.isFocused)
        }
        compose.waitForIdle()
        scene.tap(scene.pointAt("Name", 2))
        compose.waitUntil(10_000) { originalField.isFocused && view.height <= withKeyboard && scene.keyboardIdle() }
        compose.waitForIdle()
        scene.assertPlacement("More")
        val panStart = scene.pointAt("Name", 1)
        scene.drag(panStart, panStart.first + 200 * view.resources.displayMetrics.density to panStart.second)
        compose.runOnUiThread {
            val rows = view.editableText.getSpans(0, view.length(), TfTableRow::class.java)
            assertTrue("all rows keep their shared pan", rows.all { it.scroll === rows.first().scroll })
            assertEquals("the drag pans back to the first column", 0f, rows.first().scroll.x)
            assertSame("a table drag keeps cell editing open", originalField, scene.fieldInWindow())
        }
        cellKey("three", 2, code = android.view.KeyEvent.KEYCODE_ENTER)
        cellKey("tail", 2, code = android.view.KeyEvent.KEYCODE_ENTER)
        cellKey("", 1, shift = true)
        cellKey("", 0, shift = true)
        cellKey("", 1)
        cellKey("", 0, shift = true)
        for ((column, label) in listOf(2 to "three", 1 to "two", 0 to "one", 2 to "More", 1 to "Owner", 0 to "Name")) cellKey(label, column, shift = true)
        assertEquals("navigation changes no note text", before, readOnMainThread { view.text.toString() })
        scene.tap(scene.pointAt("After"))
        compose.waitUntil(10_000) { scene.field() == null && view.isFocused }
        assertTrue("an outside note tap retains the keyboard", scene.keyboardVisible())
        assertEquals("leaving a cell changes no note text", before, readOnMainThread { view.text.toString() })
        scene.tap(scene.pointAt("Name", 0))
        compose.waitUntil(10_000) { scene.field() != null }
        val hide = Localization.fromGeneratedCatalogs(listOf("en"), "en-US").localizedText("editor.toolbar.dismissKeyboard")
        compose.onNodeWithContentDescription(hide).performClick()
        compose.waitUntil(10_000) { scene.field() == null }
        assertEquals("Done changes no note text", before, readOnMainThread { view.text.toString() })
    }

    @Test
    fun hidingTheKeyboardClosesTheFocusedCellAndItsKeyboard() = compose.withTextFirstScreen(
        "| Name | Owner |\n| - | - |\n| one | two |\n\n" + "ordinary note text ".repeat(10) + "\n",
        nativeTheme = tableSceneTheme,
    ) { view, _ ->
        val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
        compose.runOnUiThread { view.revealRange(0, 0) }
        scene.tap(scene.pointAt("Name", 0))
        compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() }
        val before = readOnMainThread { view.text.toString() }
        val hide = Localization.fromGeneratedCatalogs(listOf("en"), "en-US").localizedText("editor.toolbar.dismissKeyboard")
        compose.onNodeWithContentDescription(hide).performClick()
        compose.waitUntil(10_000) { scene.field() == null }
        compose.waitUntil(10_000) { !scene.keyboardVisible() }
        assertEquals("Leaving the cell preserves note text", before, readOnMainThread { view.text.toString() })
    }

    @Test
    fun aHeightOnlyFindBarChangeKeepsTheTablesHorizontalPan() = compose.withTextFirstScreen(
        "| Name | Owner | More |\n| - | - | - |\n| one | two | three |\n\n" + "ordinary note text ".repeat(10) + "\n",
        nativeTheme = tableSceneTheme,
    ) { view, _ ->
        val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
        compose.runOnUiThread { view.revealRange(0, 0) }
        scene.tap(scene.pointAt("Name", 0))
        compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() && scene.keyboardIdle() }
        val field = checkNotNull(scene.field())
        val connection = scene.connection()
        connection.handler!!.post {
            repeat(2) {
                val down = android.view.KeyEvent(0, 0, android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_TAB, 0)
                connection.sendKeyEvent(down)
                connection.sendKeyEvent(android.view.KeyEvent.changeAction(down, android.view.KeyEvent.ACTION_UP))
            }
        }
        compose.waitUntil(10_000) { field.placementTarget(view)?.column == 2 }
        compose.waitForIdle()
        var height = 0
        compose.runOnUiThread {
            val row = view.editableText.getSpans(0, view.length(), TfTableRow::class.java).first()
            row.scrollBy(-row.scroll.x)
            view.redrawTableRows()
            height = view.height
        }
        val strings = Localization.fromGeneratedCatalogs(listOf("en"), "en-US")
        compose.onNodeWithContentDescription(strings.localizedText("notes.actions.moreAccessibilityLabel")).performClick()
        compose.onNodeWithText(strings.localizedText("editor.find.open")).performClick()
        compose.waitUntil(10_000) { view.height != height && scene.keyboardIdle() }
        compose.waitForIdle()
        compose.runOnUiThread {
            assertSame("opening Find keeps the existing cell editor", field, scene.fieldInWindow())
            val row = view.editableText.getSpans(0, view.length(), TfTableRow::class.java).first()
            assertEquals("a height-only viewport change must not undo the reader's horizontal pan", 0f, row.scroll.x)
        }
    }

    /** A tap on the empty box of a short row, with a cell already open, creates that cell and stays in the table. */
    @Test
    fun tappingAShortRowsEmptyBoxWithACellOpenEntersItAndKeepsTheFieldOpen() = compose.withTextFirstScreen(
        "| Name | Owner | Role |\n| - | - | - |\n| one | two | three |\n| short |\n\n" + "ordinary note text ".repeat(10) + "\n",
        nativeTheme = tableSceneTheme,
    ) { view, _ ->
        val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
        compose.runOnUiThread { view.revealRange(0, 0) }
        scene.tap(scene.pointAt("Name", 0))
        compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() }
        scene.tap(scene.pointAt("short", 1))
        compose.waitUntil(10_000) { scene.field()?.placementTarget(view)?.column == 1 }
        compose.waitForIdle()
        assertNotNull("The cell it created stays open", scene.field())
        assertEquals("The field is on the box that was tapped", 1, scene.field()!!.placementTarget(view)!!.column)
    }

    @Test
    fun openingACellTransfersTheAlreadyVisibleNoteKeyboard() = compose.withTextFirstScreen(
        "| Name | Owner |\n| - | - |\n| one | two |\n\n" + "ordinary note text ".repeat(10) + "\n",
        nativeTheme = tableSceneTheme,
    ) { view, _ ->
        val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
        compose.runOnUiThread { view.revealRange(0, 0) }
        scene.tap(scene.pointAt("ordinary"))
        compose.waitUntil(10_000) { view.isFocused && scene.keyboardVisible() && scene.keyboardIdle() }
        val before = readOnMainThread { view.text.toString() }
        scene.tap(scene.pointAt("Name", 0))
        compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() && scene.keyboardIdle() }
        assertFalse("cell input replaces note input focus", view.isFocused)
        scene.assertPlacement("Name")
        assertEquals(before, readOnMainThread { view.text.toString() })
    }

    /**
     * A typed `|`, Tab and Enter each move the open field to another cell while the keyboard keeps sending keys: none
     * is lost. The field stays on one live connection; a restart there dropped the keys sent until the keyboard
     * rebound (v2.0.5/v2.0.6 RC on Gboard: "Red | green apples" saved as `| Red | greeapples |`).
     */
    @Test
    fun keysTypedRightAfterTheFieldMovesToAnotherCellAllLand() = TestKeyboard.use { keyboard ->
        compose.withTextFirstScreen(
            "| Name | Owner |\n| - | - |\n|  | two |\n\n" + "ordinary note text ".repeat(10) + "\n",
            nativeTheme = tableSceneTheme,
        ) { view, _ ->
            val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
            compose.runOnUiThread { view.revealRange(0, 0) }
            scene.tap(scene.pointAt("two", 0))
            compose.waitUntil(10_000) { scene.field()?.let { it.isFocused && it.placementTarget(view)?.column == 0 } == true }
            val (x, y, z) = listOf("x", "y", "z").map { it.repeat(60) }
            // The first `|` leaves an empty cell for an empty one: the field's text and caret do not change.
            keyboard.type("|Red |$x\t$y\n$z", android.view.inputmethod.EditorInfo.IME_ACTION_NONE)
            fun rows() = readOnMainThread { view.text.toString() }.lines().filter { it.startsWith("|") }.drop(2)
            val expected = listOf("| |Red |$x | two$y |", "|  |  |  | $z |")
            runCatching { compose.waitUntil(10_000) { rows() == expected } }
            assertEquals("every key typed across the cell moves lands", expected, rows())
        }
    }

    /**
     * toolbar.md: Add in the size picker puts the caret in the new table's first header cell with its field open, as a
     * tap on that cell gives; the field takes the keyboard from the note, and the keyboard's caps mode is a sentence
     * start's, so typing lands there capitalised.
     */
    @Test
    fun addingATableFromThePickerOpensItsFirstHeaderCell() = compose.withTextFirstScreen(
        "Shopping list for today\n\n" + "ordinary note text ".repeat(10) + "\n",
        nativeTheme = tableSceneTheme,
    ) { view, _ ->
        val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
        val strings = Localization.fromGeneratedCatalogs(listOf("en"), "en-US")
        compose.runOnUiThread {
            val at = view.text.toString().indexOf("today") + "today".length
            view.revealRange(0, 0)
            view.engine!!.hostSelect(at, at)
            view.showKeyboard()
        }
        compose.waitUntil(10_000) { view.isFocused && scene.keyboardVisible() && scene.keyboardIdle() }
        compose.onNodeWithContentDescription(strings.localizedText("editor.toolbar.table")).performScrollTo().performClick()
        compose.onNodeWithText(strings.localizedText("editor.tablePicker.add")).performClick()
        compose.waitUntil(10_000) { "| --- |" in readOnMainThread { view.text.toString() } }
        runCatching { compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() } }
        assertTrue("Add opens a cell field with the keyboard", scene.field()?.isFocused == true)
        assertFalse("the cell's field, not the note, takes the keys", readOnMainThread { view.isFocused })
        val header = readOnMainThread { view.text.toString().indexOf("\n|") + 1 }
        compose.runOnUiThread {
            val target = checkNotNull(scene.fieldInWindow()!!.placementTarget(view))
            assertEquals("the field is on the header row", header, target.rowStart)
            assertEquals("the field is on the first column", 0, target.column)
        }
        val connection = scene.connection()
        var caps = 0
        compose.runOnUiThread { caps = connection.getCursorCapsMode(android.text.TextUtils.CAP_MODE_SENTENCES) }
        assertNotEquals("the empty cell asks for a capital", 0, caps)
        connection.handler!!.post { connection.commitText("Apples", 1) }
        compose.waitUntil(10_000) { scene.field()?.text?.toString() == "Apples" }
        assertEquals("typing lands in the header's first cell", "| Apples |  |",
            readOnMainThread { view.text.toString() }.lines().first { it.startsWith("|") })
    }

    @Test fun closingPlainNoteFindDismissesTheQueryKeyboard() = findCloseKeyboard(cell = false)
    @Test fun closingCellFindDismissesTheQueryKeyboard() = findCloseKeyboard(cell = true)
    @Test fun closingFindKeepsTheCellsOwnKeyboard() = findCloseKeyboard(cell = true, cellFocus = true)

    private fun findCloseKeyboard(cell: Boolean, cellFocus: Boolean = false) = compose.withTextFirstScreen(
        (if (cell) "| Name | Owner |\n| - | - |\n| one | two |\n\n" else "") + "ordinary note text ".repeat(10) + "\n",
        nativeTheme = tableSceneTheme,
    ) { view, _ ->
        val scene = TableCellScene(view, compose.activity) { action -> compose.runOnUiThread(action) }
        if (cell) {
            compose.runOnUiThread { view.revealRange(0, 0) }
            scene.tap(scene.pointAt("Name", 0))
            compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() && scene.keyboardIdle() }
        }
        val strings = Localization.fromGeneratedCatalogs(listOf("en"), "en-US")
        compose.onNodeWithContentDescription(strings.localizedText("notes.actions.moreAccessibilityLabel")).performClick()
        compose.onNodeWithText(strings.localizedText("editor.find.open")).performClick()
        compose.waitUntil(10_000) { scene.queryFocused() && scene.keyboardVisible() && scene.keyboardIdle() }
        val instrumentation = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
        instrumentation.sendStringSync(if (cell) "Name" else "ordinary")
        val beforeStep = view.appliedSeq
        instrumentation.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_ENTER)
        compose.waitUntil(10_000) { view.appliedSeq > beforeStep }
        if (cell && !cellFocus) {
            compose.waitForIdle()
            // The query keeps the keyboard on a cell's match, the note painting the match (mobile/find.md).
            assertTrue("the query keeps focus on the cell's match", scene.queryFocused())
            assertTrue("no cell field has focus", readOnMainThread { scene.fieldInWindow()?.isFocused != true })
        }
        if (cellFocus) {
            scene.tap(scene.pointAt("Name", 0))
            compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() && scene.keyboardIdle() }
        }
        val before = readOnMainThread { view.text.toString() }
        val selection = readOnMainThread { view.selectionStart to view.selectionEnd }
        compose.onNodeWithContentDescription(strings.localizedText("editor.find.close")).performClick()
        if (cellFocus) compose.waitUntil(10_000) { scene.field()?.isFocused == true && scene.keyboardVisible() && scene.keyboardIdle() }
        else compose.waitUntil(10_000) { !scene.queryFocused() && !scene.keyboardVisible() }
        assertEquals("Find close preserves note text", before, readOnMainThread { view.text.toString() })
        assertEquals("Find close preserves the selection", selection, readOnMainThread { view.selectionStart to view.selectionEnd })
    }
}
