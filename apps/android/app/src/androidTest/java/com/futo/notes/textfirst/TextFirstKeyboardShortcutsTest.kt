package com.futo.notes.textfirst

import android.content.ClipData
import android.content.ClipboardManager
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.activity.ComponentActivity
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import com.futo.notes.storage.StorageMigrationGate
import java.io.File
import java.util.UUID
import kotlin.coroutines.resume
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.GlobalScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Test
import uniffi.futo_notes_ffi.NoteStore

/** A keyboard's own Ctrl shortcut keys (FUTO Keyboard's Select all, Copy, Cut, Paste, Undo, Redo) through its input connection. */
class TextFirstKeyboardShortcutsTest {
    /**
     * github#68: FUTO Keyboard's Select all, Copy, Cut, Paste, Undo and Redo keys send Ctrl chords through the input
     * connection, as a hardware keyboard would; the connection dropped them, so none of them did anything. They run in
     * order with the keyboard's other input, and only on their exact modifiers.
     */
    @Test fun theKeyboardsCtrlChordsAreTheNotesShortcutsInTheNoteAndCell() {
        for (cell in listOf(false, true)) {
            val source = if (cell) "| Meeting | Owner |\n| --- | --- |\n" else "Meeting **room**\n"
            textFirstSession(source) { c ->
                val clipboard = c.view.context.getSystemService(ClipboardManager::class.java)
                suspend fun setClip(text: String) = withContext(Dispatchers.Main) { clipboard.setPrimaryClip(ClipData.newPlainText(null, text)) }
                suspend fun clip(): String? = withContext(Dispatchers.Main) { clipboard.primaryClip?.getItemAt(0)?.text?.toString()?.trimEnd('\n') }
                setClip("old")
                if (cell) {
                    assertTrue(c.selectDisplayRange(2, 9))
                    val field = c.cellView!!
                    (c.view.parent as android.view.ViewGroup).addView(field,
                        android.view.ViewGroup.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                            android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
                    field.requestFocus()
                    field.measure(android.view.View.MeasureSpec.makeMeasureSpec(c.view.width, android.view.View.MeasureSpec.EXACTLY),
                        android.view.View.MeasureSpec.makeMeasureSpec(c.view.height, android.view.View.MeasureSpec.AT_MOST))
                    field.layout(0, 0, field.measuredWidth, field.measuredHeight)
                } else c.select(0)
                val field = if (cell) c.cellView!! else c.view
                val connection = field.onCreateInputConnection(EditorInfo())!!
                // FUTO Keyboard's sendDownUpKeyEvent: a virtual key carrying only its modifiers (META_CTRL_ON).
                fun key(action: Int, code: Int, meta: Int = KeyEvent.META_CTRL_ON) = KeyEvent(0, 0, action, code, 0, meta,
                    android.view.KeyCharacterMap.VIRTUAL_KEYBOARD, 0, KeyEvent.FLAG_SOFT_KEYBOARD or KeyEvent.FLAG_KEEP_TOUCH_MODE)
                fun android.view.inputmethod.InputConnection.chord(code: Int, meta: Int = KeyEvent.META_CTRL_ON) {
                    sendKeyEvent(key(KeyEvent.ACTION_DOWN, code, meta))
                    sendKeyEvent(key(KeyEvent.ACTION_UP, code, meta))
                }
                suspend fun ime(call: android.view.inputmethod.InputConnection.() -> Unit) = textFirstIme(c, cell, connection, call)
                suspend fun until(what: String, done: () -> Boolean) {
                    val deadline = System.currentTimeMillis() + 5_000
                    while (!done()) { assertTrue("cell=$cell: never $what", System.currentTimeMillis() < deadline); delay(20) }
                }
                suspend fun selected(start: Int, end: Int) =
                    until("selected $start..$end, saw ${field.selectionStart}..${field.selectionEnd}") { field.selectionStart == start && field.selectionEnd == end }
                val word = "Meeting"
                val all = if (cell) word.length else "Meeting room\n".length

                // Select all from a collapsed caret, then Copy.
                ime { setSelection(3, 3) }
                ime { chord(KeyEvent.KEYCODE_A) }
                selected(0, all)
                ime { chord(KeyEvent.KEYCODE_C) }
                assertEquals(if (cell) word else "Meeting **room**", clip())
                assertEquals(source, c.sourceText())

                // Other modifiers are not these shortcuts: Ctrl+Alt+X (Strikethrough on a hardware keyboard) and
                // Ctrl+Meta+X cut nothing.
                setClip("old")
                ime { chord(KeyEvent.KEYCODE_X, KeyEvent.META_CTRL_ON or KeyEvent.META_ALT_ON) }
                ime { chord(KeyEvent.KEYCODE_X, KeyEvent.META_CTRL_ON or KeyEvent.META_META_ON) }
                assertEquals(source, c.sourceText())
                assertEquals("old", clip())

                // Cut takes the range the keyboard selected, not one it selects after, in the same batch.
                ime { beginBatchEdit(); setSelection(0, 4); chord(KeyEvent.KEYCODE_X); setSelection(1, 1); endBatchEdit() }
                assertEquals("Meet", clip())
                val cut = if (cell) "| ing | Owner |\n| --- | --- |\n" else "ing **room**\n"
                assertEquals(cut, c.sourceText())
                ime { chord(KeyEvent.KEYCODE_Z) }
                assertEquals(source, c.sourceText())

                // Paste, then the text the keyboard commits after it in the same batch lands after the paste.
                ime { setSelection(0, 0); beginBatchEdit(); chord(KeyEvent.KEYCODE_V); commitText("!", 1); endBatchEdit() }
                val pasted = if (cell) "| Meet!Meeting | Owner |\n| --- | --- |\n" else "Meet!Meeting **room**\n"
                assertEquals(pasted, c.sourceText())
                // A key-up alone is no second paste.
                ime { sendKeyEvent(key(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_V)) }
                assertEquals(pasted, c.sourceText())

                // Select all, then the keyboard's next letter replaces the whole selection, in the same batch.
                ime { beginBatchEdit(); chord(KeyEvent.KEYCODE_A); commitText("x", 1); endBatchEdit() }
                val replaced = if (cell) "| x | Owner |\n| --- | --- |\n" else "x"
                assertEquals(replaced, c.sourceText())
                ime { chord(KeyEvent.KEYCODE_Z) }
                assertEquals(pasted, c.sourceText())
                ime { chord(KeyEvent.KEYCODE_Z, KeyEvent.META_CTRL_ON or KeyEvent.META_SHIFT_ON) }
                assertEquals(replaced, c.sourceText())
                ime { chord(KeyEvent.KEYCODE_Z) }
                assertEquals(pasted, c.sourceText())
                ime { chord(KeyEvent.KEYCODE_Y) }
                assertEquals(replaced, c.sourceText())

                // Text the keyboard is still composing is part of what Select all and Copy take.
                ime { setSelection(1, 1); setComposingText("s", 1); chord(KeyEvent.KEYCODE_A); chord(KeyEvent.KEYCODE_C) }
                assertEquals("xs", clip())
                assertEquals(if (cell) "| xs | Owner |\n| --- | --- |\n" else "xs", c.sourceText())
                // Even when the composing word is all the text there is: Select all takes it, not a collapsed caret.
                ime { setSelection(0, 2); setComposingText("word", 1); chord(KeyEvent.KEYCODE_A); chord(KeyEvent.KEYCODE_C) }
                assertEquals("word", clip())
                assertEquals(if (cell) "| word | Owner |\n| --- | --- |\n" else "word", c.sourceText())
            }
        }
    }

    /**
     * Select all over a word the keyboard is still composing ("prefix wor") commits that word. A hardware Ctrl+A or the
     * text menu's Select all restarts the keyboard once, so its old connection cannot commit its word over the whole
     * selection; the keyboard's own Ctrl+A does not restart the connection that sent it, which would drop the rest of
     * its batch (a Copy after it).
     */
    @Test fun selectAllOverAComposingWordRestartsTheKeyboardOnlyWhenTheKeyboardDidNotSendIt() {
        for (route in listOf("hardware", "menu", "keyboard")) textFirstSession("prefix ") { c ->
            c.select(7)
            val connection = c.view.onCreateInputConnection(EditorInfo())!!
            textFirstIme(c, connection = connection) { setComposingText("wor", 1) }
            val before = c.imeResets
            when (route) {
                "hardware" -> withContext(Dispatchers.Main) {
                    c.view.onKeyDown(KeyEvent.KEYCODE_A, KeyEvent(0, 0, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_A, 0, KeyEvent.META_CTRL_ON))
                }
                "menu" -> withContext(Dispatchers.Main) { c.view.onTextContextMenuItem(android.R.id.selectAll) }
                else -> textFirstIme(c, connection = connection) { beginBatchEdit(); ctrl(KeyEvent.KEYCODE_A); ctrl(KeyEvent.KEYCODE_C); endBatchEdit() }
            }
            if (route == "keyboard") {
                val clipboard = c.view.context.getSystemService(ClipboardManager::class.java)
                assertEquals("prefix wor", withContext(Dispatchers.Main) { clipboard.primaryClip?.getItemAt(0)?.text?.toString() })
            }
            withTimeout(5_000) { while (c.view.selectionStart != 0 || c.view.selectionEnd != "prefix wor".length) delay(20) }
            textFirstIme(c, connection = connection) {} // the reset is posted to the UI thread before this returns
            assertEquals(route, before + if (route == "keyboard") 0 else 1, c.imeResets)
            assertEquals(route, "prefix wor", c.sourceText())
        }
    }

    /**
     * Shortcuts made while the note is still opening (the quick first screens take input, the whole open is held) wait
     * for it in order: Paste reads the clipboard after the Cut before it, not when its key arrived.
     */
    @Test fun aPasteMadeWhileTheNoteOpensPastesWhatTheCutBeforeItTook() = whileTheNoteOpens({
        for (code in listOf(KeyEvent.KEYCODE_A, KeyEvent.KEYCODE_X, KeyEvent.KEYCODE_V)) ctrl(code)
    }) { body, source ->
        assertNotEquals("pasted the clipboard from before the Cut", "old", source)
        assertEquals(body.trimEnd('\n'), source.trimEnd('\n'))
    }

    /** A word the keyboard commits in the batch of its Select all while the note opens still means that word. */
    @Test fun aWordCommittedInTheBatchOfASelectAllWhileTheNoteOpensReplacesThatWord() {
        for (menu in listOf(true, false)) whileTheNoteOpens({
            beginBatchEdit(); setComposingText("wor", 1)
            if (menu) performContextMenuAction(android.R.id.selectAll) else ctrl(KeyEvent.KEYCODE_A)
            commitText("world", 1); endBatchEdit()
        }) { body, source ->
            assertTrue("menu=$menu: the note is still there: ${source.take(40)}", "Section 999" in source)
            assertEquals("menu=$menu: the word, once", body.length + "world".length, source.length)
        }
    }

    /** A long note opened with its whole open held; [input] runs in one keyboard turn, then [check] sees the opened source. */
    private fun whileTheNoteOpens(input: InputConnection.() -> Unit, check: (String, String) -> Unit) = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val root = File(context.cacheDir, "shortcut-open-${UUID.randomUUID()}").apply { check(mkdirs()) }
        val scenario = ActivityScenario.launch(ComponentActivity::class.java)
        val store = NoteStore(root.path)
        val gate = StorageMigrationGate()
        val release = CompletableDeferred<Unit>()
        val held = CompletableDeferred<Unit>()
        @OptIn(kotlinx.coroutines.DelicateCoroutinesApi::class)
        GlobalScope.launch { gate.runAccess { held.complete(Unit); release.await() } }
        held.await()
        lateinit var controller: TextFirstController
        var initialized = false
        try {
            val body = (0 until 1000).joinToString("") { "## Section $it\n\nProse $it with **bold** words.\n\n" }
            store.createNote("long", "", body)
            withContext(Dispatchers.Main) {
                context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(null, "old"))
                suspendCancellableCoroutine<Unit> { done ->
                    scenario.onActivity { activity ->
                        controller = createTextFirstController(activity, { store }, root, gate)
                        initialized = true
                        activity.setContentView(controller.view)
                        done.resume(Unit)
                    }
                }
                controller.open("long") { assertNull(it) }
            }
            withTimeout(10_000) { while (withContext(Dispatchers.Main) { controller.view.length() } <= 1) delay(5) }
            assertFalse("still opening", withContext(Dispatchers.Main) { controller.opened })
            val connection = withContext(Dispatchers.Main) { controller.view.onCreateInputConnection(EditorInfo())!! }
            withContext(Dispatchers.Main) {
                suspendCancellableCoroutine<Unit> { done -> connection.handler!!.post { connection.input(); done.resume(Unit) } }
            }
            release.complete(Unit)
            withTimeout(30_000) { while (!withContext(Dispatchers.Main) { controller.opened }) delay(5) }
            check(body, controller.sourceText()!!)
        } finally {
            release.complete(Unit)
            if (initialized) withContext(Dispatchers.Main) { controller.discard(); controller.dispose() }
            scenario.close()
            store.destroy()
            root.deleteRecursively()
        }
    }

    /** The note "prefix " (caret at its end) or a cell holding "Meeting" (caret at its end), and its input connection. */
    private suspend fun field(c: TextFirstController, cell: Boolean): InputConnection = withContext(Dispatchers.Main) {
        if (cell) {
            assertTrue(c.selectDisplayRange(9, 9))
            val field = c.cellView!!
            (c.view.parent as android.view.ViewGroup).addView(field, android.view.ViewGroup.LayoutParams(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
            field.requestFocus()
            field.onCreateInputConnection(EditorInfo())!!
        } else { c.select(7); c.view.onCreateInputConnection(EditorInfo())!! }
    }

    /**
     * The keyboard's Ctrl+A while it composes a word, then its commit of that word in the same batch (the update it sent
     * before it saw the selection): the word is replaced, as in a stock TextView, not the whole note or cell.
     */
    @Test fun aWordTheKeyboardCommitsInTheBatchOfItsSelectAllReplacesThatWord() {
        for (cell in listOf(false, true)) {
            for (followUp in listOf("commit", "compose")) {
                val source = if (cell) "| Meeting | Owner |\n| --- | --- |\n" else "prefix "
                textFirstSession(source) { c ->
                    val connection = field(c, cell)
                    val word = if (cell) "s" else "wor"
                    val next = if (cell) "ss" else "world"
                    textFirstIme(c, cell, connection) {
                        beginBatchEdit(); setComposingText(word, 1); ctrl(KeyEvent.KEYCODE_A)
                        if (followUp == "commit") commitText(next, 1) else setComposingText(next, 1)
                        endBatchEdit()
                    }
                    textFirstIme(c, cell, connection) { finishComposingText() }
                    val expected = if (cell) "| Meetingss | Owner |\n| --- | --- |\n" else "prefix world"
                    assertEquals("cell=$cell $followUp", expected, c.sourceText())
                }
            }
        }
    }

    /** The keyboard's Select all as a context-menu action, then its Ctrl+C in the same turn: the Copy sees the whole note. */
    @Test fun aContextMenuSelectAllIsInOrderWithTheKeyboardsShortcuts() = textFirstSession("alpha beta") { c ->
        val clipboard = c.view.context.getSystemService(ClipboardManager::class.java)
        withContext(Dispatchers.Main) { clipboard.setPrimaryClip(ClipData.newPlainText(null, "old")) }
        c.select(0)
        textFirstIme(c) { performContextMenuAction(android.R.id.selectAll); ctrl(KeyEvent.KEYCODE_C) }
        assertEquals("alpha beta", withContext(Dispatchers.Main) { clipboard.primaryClip?.getItemAt(0)?.text?.toString() })
        c.select(0, 5)
        textFirstIme(c) { performContextMenuAction(android.R.id.cut); performContextMenuAction(android.R.id.paste); commitText("!", 1) }
        assertEquals("alpha! beta", c.sourceText())
        // Paste as plain text keeps its place too: the Cut after it cuts what it pasted.
        withContext(Dispatchers.Main) { clipboard.setPrimaryClip(ClipData.newPlainText(null, "old")) }
        c.select(0, 6)
        textFirstIme(c) {
            performContextMenuAction(android.R.id.pasteAsPlainText)
            performContextMenuAction(android.R.id.selectAll); performContextMenuAction(android.R.id.cut)
        }
        assertEquals("", c.sourceText())
        assertEquals("old beta", withContext(Dispatchers.Main) { clipboard.primaryClip?.getItemAt(0)?.text?.toString() })
    }

    /** The keyboard's Undo and Redo menu actions keep their place before a paste in the same turn. */
    @Test fun aContextMenuUndoOrRedoIsInOrderWithAPasteAfterIt() = textFirstSession("a") { c ->
        val clipboard = c.view.context.getSystemService(ClipboardManager::class.java)
        withContext(Dispatchers.Main) { clipboard.setPrimaryClip(ClipData.newPlainText(null, "P")) }
        c.select(1)
        textFirstIme(c) { commitText("x", 1) }
        textFirstIme(c) { performContextMenuAction(android.R.id.undo); performContextMenuAction(android.R.id.pasteAsPlainText) }
        assertEquals("aP", c.sourceText())
        textFirstIme(c) { performContextMenuAction(android.R.id.undo) }
        assertEquals("a", c.sourceText())
        textFirstIme(c) { performContextMenuAction(android.R.id.redo); performContextMenuAction(android.R.id.pasteAsPlainText) }
        assertEquals("aPP", c.sourceText())
    }

    private fun InputConnection.ctrl(code: Int) {
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
            sendKeyEvent(KeyEvent(0, 0, action, code, 0, KeyEvent.META_CTRL_ON,
                android.view.KeyCharacterMap.VIRTUAL_KEYBOARD, 0, KeyEvent.FLAG_SOFT_KEYBOARD or KeyEvent.FLAG_KEEP_TOUCH_MODE))
        }
    }
}
