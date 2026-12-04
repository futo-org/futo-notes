package com.futo.notes.textfirst

import android.view.KeyEvent
import org.junit.Assert.*
import org.junit.Test

/** The cell's typing, grip actions, column widths and short-row taps, through the keyboard's own calls and the note file. */
class TextFirstTableEditingTest {
    /** Typing "But you let me" word by word with the keyboard's own calls, spaces included. */
    @Test fun aCellKeepsTheSpacesTypedAtItsEdgeAndTheKeyboardReadsTheSameText() = textFirstSession(
        "| Item | Note |\n| --- | --- |\n| Bread |  |\n",
    ) { c ->
        val at = c.view.text.toString().indexOf("Bread")
        assertTrue(c.selectDisplayRange(at, at + 5))
        textFirstIme(c, cell = true) { sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_TAB)) }
        assertEquals("", c.cellView!!.text.toString())
        for (word in listOf("But", " ", "you", " ", "let", " ", "me")) {
            textFirstIme(c, cell = true) { commitText(word, 1) }
            val field = c.cellView!!
            val typed = field.text.toString()
            assertEquals("The field shows what the engine holds, edge spaces included", typed.length, field.selectionStart)
            if (word == " ") assertTrue("A typed space at the cell's edge is in the field", typed.endsWith(" "))
            textFirstIme(c, cell = true) {
                assertEquals("The keyboard reads the field's text before the caret", typed, getTextBeforeCursor(100, 0).toString())
                assertEquals("", getTextAfterCursor(100, 0).toString())
                assertEquals("The keyboard's caps mode follows the field's text", android.text.TextUtils.getCapsMode(typed, typed.length, android.text.TextUtils.CAP_MODE_SENTENCES), getCursorCapsMode(android.text.TextUtils.CAP_MODE_SENTENCES))
            }
        }
        assertEquals("| Item | Note |\n| --- | --- |\n| Bread | But you let me |\n", c.sourceText())
        // A typed trailing space is kept by the field while the cell is open.
        textFirstIme(c, cell = true) { commitText(" ", 1) }
        assertEquals("But you let me ", c.cellView!!.text.toString())
        assertEquals("But you let me ".length, c.cellView!!.selectionStart)
    }

    /** A Backspace shrinks the content; the row's own padding space must not become field text. */
    @Test fun aBackspaceDoesNotPullTheRowsPaddingIntoTheField() = textFirstSession(
        "| h |\n| --- |\n| abc |\n",
    ) { c ->
        val at = c.view.text.toString().indexOf("abc")
        assertTrue(c.selectDisplayRange(at + 3, at + 3))
        textFirstIme(c, cell = true) { deleteSurroundingText(1, 0) }
        assertEquals("ab", c.cellView!!.text.toString())
        assertTrue(c.selectDisplayRange(at + 2, at + 2))
        textFirstIme(c, cell = true) { commitText("X", 1) }
        assertEquals("| h |\n| --- |\n| abX |\n", c.sourceText())
    }

    /** Selecting the whole field, trailing space included, and composing over it: the window cannot index past the text. */
    @Test fun composingOverASelectedCellWithATrailingSpaceDoesNotCrash() = textFirstSession(
        "| h |\n| --- |\n| Word |\n",
    ) { c ->
        val at = c.view.text.toString().indexOf("Word")
        assertTrue(c.selectDisplayRange(at + 4, at + 4))
        textFirstIme(c, cell = true) { commitText(" ", 1) }
        textFirstIme(c, cell = true) { setSelection(0, 5) }
        textFirstIme(c, cell = true) { setComposingText("x", 1) }
        val field = c.cellView!!
        val text = field.text.toString()
        assertTrue("The field holds the composition: '$text' / source ${c.sourceText()?.replace("\n", "/")}", text.contains("x"))
        val composing = field.editableText.getSpans(0, text.length, android.text.style.UnderlineSpan::class.java)
        for (span in composing) assertTrue(field.editableText.getSpanEnd(span) <= text.length)
        textFirstIme(c, cell = true) { finishComposingText() }
    }

    @Test fun aRowActionAndItsUndoAreOneStepEachAndDeleteTableComesBackWithItsCell() = textFirstSession(
        "Top\n\n| h1 | h2 |\n| --- | --- |\n| d1 | d2 |\n\nEnd\n",
    ) { c ->
        val source = c.sourceText()!!
        val at = c.view.text.toString().indexOf("d1")
        assertTrue(c.selectDisplayRange(at, at))
        c.tableCommand(uniffi.futo_notes_ffi.EditorTableCommand.INSERT_ROW_BELOW)
        assertEquals(source.replace("| d1 | d2 |\n", "| d1 | d2 |\n|  |  |\n"), c.sourceText())
        c.undo()
        assertEquals("One Undo step, byte-identical", source, c.sourceText())
        assertEquals("d1", c.cellView!!.text.toString())
        c.deleteTable()
        assertEquals("Top\n\n\n\nEnd\n", c.sourceText())
        assertNull("The table's cell has closed with it", c.cellView)
        c.undo()
        assertEquals("One Undo step, byte-identical", source, c.sourceText())
        assertEquals("Undo brings the table back with its cell open", "d1", c.cellView?.text.toString())
    }

    @Test fun undoingTwoDeletedTablesReopensEachOnTheCellItWasDeletedFrom() = textFirstSession(
        "Top\n\n| a1 | a2 |\n| --- | --- |\n| b1 | b2 |\n\nMid\n\n| c1 | c2 |\n| --- | --- |\n| d1 | d2 |\n\nEnd\n",
    ) { c ->
        val source = c.sourceText()!!
        c.selectDisplayRange(c.view.text.toString().indexOf("b2"), c.view.text.toString().indexOf("b2"))
        c.deleteTable()
        kotlinx.coroutines.withTimeout(5_000) { while (c.view.text.toString().contains("b2")) kotlinx.coroutines.delay(20) }
        val second = c.view.text.toString().indexOf("d2")
        assertTrue(c.selectDisplayRange(second, second))
        c.deleteTable()
        val gone = c.sourceText()
        kotlinx.coroutines.withTimeout(5_000) { while (c.sourceText() == gone && c.sourceText()!!.contains("d2")) kotlinx.coroutines.delay(20) }
        suspend fun undoUntil(restored: String) {
            c.undo()
            kotlinx.coroutines.withTimeout(5_000) { while (c.cellView?.text?.toString() != restored) kotlinx.coroutines.delay(20) }
        }
        undoUntil("d2")
        c.undo()
        kotlinx.coroutines.withTimeout(5_000) { while (c.sourceText() != source) kotlinx.coroutines.delay(20) }
        kotlinx.coroutines.delay(300)
        assertEquals("The first table reopens on the cell it was deleted from, not its header", "b2", c.cellView?.text.toString())
    }

    @Test fun aLinkInARowSetTallByItsNeighbourIsHitWhereItIsDrawnNotAtTheRowTop() = textFirstSession(
        "| h1 | h2 |\n| --- | --- |\n| ${"tall ".repeat(60)}| [lnk](https://example.com) |\n",
    ) { c ->
        val view = c.view
        kotlinx.coroutines.withTimeout(5_000) { while (view.layout == null || view.editableText.getSpans(0, view.editableText.length, TfTableRow::class.java).isEmpty()) kotlinx.coroutines.delay(20) }
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) {
            val e = view.editableText
            val row = e.getSpans(0, e.length, TfTableRow::class.java).single { !it.row.header }
            val l = view.layout
            val line = l.getLineForOffset(e.getSpanStart(row))
            val top = view.totalPaddingTop + l.getLineTop(line) - view.scrollY
            val height = l.getLineBottom(line) - l.getLineTop(line)
            val x = view.totalPaddingLeft + l.getLineLeft(line) + row.cellWidth + view.style.dp(10f) + view.style.dp(8f) - view.scrollX
            assertTrue("the neighbour sets a tall row: $height", height > view.style.dp(120f))
            assertNotNull("The link is hit at the middle of the row, where it is drawn", view.tableTapAt(row, x, top + height / 2f)?.link)
            assertNull("The row's top is blank space beside the link", view.tableTapAt(row, x, top + view.style.dp(12f))?.link)
        }
    }

    @Test fun inlineCodeInACellIsDrawnOnTheChipAParagraphGives() = textFirstSession(
        "| h1 | h2 |\n| --- | --- |\n| `code` | plain |\n",
    ) { c ->
        val view = c.view
        kotlinx.coroutines.withTimeout(5_000) { while (view.layout == null || view.editableText.getSpans(0, view.editableText.length, TfTableRow::class.java).isEmpty()) kotlinx.coroutines.delay(20) }
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) {
            val e = view.editableText
            val row = e.getSpans(0, e.length, TfTableRow::class.java).single { !it.row.header }
            val l = view.layout
            val line = l.getLineForOffset(e.getSpanStart(row))
            val bitmap = android.graphics.Bitmap.createBitmap(view.width, view.height, android.graphics.Bitmap.Config.ARGB_8888)
            view.draw(android.graphics.Canvas(bitmap))
            val y = (view.totalPaddingTop + (l.getLineTop(line) + l.getLineBottom(line)) / 2 - view.scrollY)
            val left = view.totalPaddingLeft + l.getLineLeft(line) - view.scrollX
            val beforeTheLetters = bitmap.getPixel((left + view.style.dp(10f) - view.style.textSizePx * 0.1f).toInt(), y)
            val blank = bitmap.getPixel((left + row.cellWidth - view.style.dp(6f)).toInt(), y)
            assertNotEquals("The chip shows left of the code, where the cell is otherwise blank", blank, beforeTheLetters)
        }
    }

    @Test fun deleteTableRemovesATableWhoseLastRowIsALonePipe() = textFirstSession(
        "head\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n|\n\nend\n",
    ) { c ->
        val source = c.sourceText()!!
        val at = c.view.text.toString().indexOf("1")
        assertTrue(c.selectDisplayRange(at, at))
        c.deleteTable()
        kotlinx.coroutines.withTimeout(5_000) { while (c.sourceText() == source) kotlinx.coroutines.delay(20) }
        assertEquals("head\n\n\n\nend\n", c.sourceText())
    }

    @Test fun aTypedPipeWidensEveryRowOfTheTableAndItsUndoNarrowsThem() = textFirstSession(
        "| h1 | h2 |\n| --- | --- |\n| d1 | d2 |\n| d3 | d4 |\n",
    ) { c ->
        fun widths() = c.view.editableText.getSpans(0, c.view.editableText.length, TfTableRow::class.java).map { it.columns }
        val source = c.sourceText()
        val at = c.view.text.toString().indexOf("d1")
        assertTrue(c.selectDisplayRange(at + 2, at + 2))
        assertEquals(listOf(2, 2, 2), widths())
        textFirstIme(c, cell = true) { commitText("|", 1) }
        assertEquals("Every row is drawn at the table's new width", listOf(3, 3, 3), widths())
        c.undo()
        assertEquals(source, c.sourceText())
        textFirstIme(c) { }
        assertEquals(listOf(2, 2, 2), widths())
    }

    /** The report: a table that ends the note, a cell open, a tap under the table, typing. The caret stopped on the row. */
    @Test fun aTapUnderATableThatEndsTheNoteOpensALineAfterIt() = textFirstSession(
        "Some text\n| Name |  |\n| --- | --- |\n| Alice |  |",
    ) { c ->
        val view = c.view
        val source = c.sourceText()!!
        val at = view.text.toString().indexOf("Alice")
        assertTrue(c.selectDisplayRange(at, at))
        assertNotNull("The tapped cell is open", c.cellView)
        val below = view.totalPaddingTop + view.layout.height - view.scrollY + view.style.dp(40f)
        tapNoteAt(view, view.width / 2f, below)
        kotlinx.coroutines.withTimeoutOrNull(2_000) { while (c.sourceText() == source) kotlinx.coroutines.delay(20) }
        assertEquals("The tap opened a line after the table (caret at ${view.selectionStart})", "$source\n", c.sourceText())
        assertNull("The cell closed", c.cellView)
        textFirstIme(c) { commitText("after", 1) }
        assertEquals("$source\nafter", c.sourceText())
        c.undo()
        assertEquals("Undo takes the typing back", "$source\n", c.sourceText())
        c.undo()
        assertEquals("The opened line is one Undo step", source, c.sourceText())
    }

    /** A header-only table ends on its hidden delimiter row; a last row without its closing pipe gains no row. */
    @Test fun aTapUnderAHeaderOnlyOrUnclosedTableOpensALineAfterIt() {
        for (source in listOf("Top\n| A |\n| --- |", "| a |\n| --- |\n| b")) textFirstSession(source) { c ->
            val view = c.view
            tapNoteAt(view, view.width / 2f, view.totalPaddingTop + view.layout.height - view.scrollY + view.style.dp(40f))
            kotlinx.coroutines.withTimeoutOrNull(2_000) { while (c.sourceText() == source) kotlinx.coroutines.delay(20) }
            assertEquals("$source\n", c.sourceText())
            textFirstIme(c) { commitText("x", 1) }
            assertEquals("$source\nx", c.sourceText())
        }
    }

    @Test fun aHoldUnderATableThatEndsTheNoteOpensNothing() = textFirstSession(
        "Some text\n| Name |  |\n| --- | --- |\n| Alice |  |",
    ) { c ->
        val view = c.view
        val source = c.sourceText()!!
        holdNoteAt(view, view.width / 2f, view.totalPaddingTop + view.layout.height - view.scrollY + view.style.dp(40f))
        kotlinx.coroutines.delay(500)
        assertEquals(source, c.sourceText())
    }

    @Test fun anEmptyBoxOfAShortRowIsEnteredThroughItsOwnTableNotTheOneAbove() = textFirstSession(
        "| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n\ntext\n\n| P | Q | R |\n| --- | --- | --- |\n| p |\n",
    ) { c ->
        val source = c.sourceText()!!
        val view = c.view
        val row = view.text.toString().indexOf("p")
        val span = view.editableText.getSpans(row, row, TfTableRow::class.java).single()
        view.tableTouch.hooks.missing!!(view.editableText.getSpanStart(span), 2, view.appliedSeq)
        assertEquals(source.replace("| p |\n", "| p |  |  |\n"), c.sourceText())
        assertEquals("The field opens on the box that was tapped", "", c.cellView!!.text.toString())
        assertEquals(2, c.cellView!!.placementTarget(view)!!.column)
        c.undo()
        assertEquals("One Undo step, byte-identical", source, c.sourceText())
    }
}
