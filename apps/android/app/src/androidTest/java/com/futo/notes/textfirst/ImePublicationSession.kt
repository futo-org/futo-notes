package com.futo.notes.textfirst

import android.view.KeyEvent
import android.view.inputmethod.InputContentInfo
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import uniffi.futo_notes_ffi.EditorSessionException
import uniffi.futo_notes_ffi.FlushDraftResult
import uniffi.futo_notes_ffi.NoteStore

/** Records every state sent to NativeImePublisher, before its superseded-state filter or framework deduplication. */
internal class ImePublicationSession : EngineSink {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val root = File(context.cacheDir, "ime-publication-${UUID.randomUUID()}").apply { check(mkdirs()) }
    private val store = NoteStore(root.path)
    private val states = ArrayList<EngineImeState>()
    val engine = EditorEngine({ store }, "n", this, verifyMirror = true, verifySelection = true)
    val connection = EngineInputConnection(engine, object : EngineInputConnection.ViewSide {
        override fun contextMenuAction(id: Int): Unit = error("Unexpected IME menu action: $id")
        override fun navigationKey(event: KeyEvent): Unit = error("Unexpected IME navigation key: $event")
        override fun keyboardShortcut(engine: EditorEngine, id: Int): Unit {
            check(id == android.R.id.selectAll) { "Unexpected IME shortcut: $id" }
            engine.settleCompositionForSelectAll(restartKeyboard = false)
            engine.selectAllNow()
        }
        override fun imageContent(info: InputContentInfo, flags: Int): Boolean = false
    })

    fun openSession(): Unit {
        store.createNote("n", "", "alpha beta gamma")
        val opened = CountDownLatch(1)
        engine.open { assertNull(it); opened.countDown() }
        assertTrue("editor did not open", opened.await(10, TimeUnit.SECONDS))
        onEditorThread { it.imeSetSelection(8, 8) }
        takeImeStates()
    }

    fun <Value> onEditorThread(read: (EditorEngine) -> Value): Value {
        val task = FutureTask { read(engine) }
        assertTrue(engine.handler.post(task))
        return task.get(10, TimeUnit.SECONDS)
    }

    fun takeImeStates(): List<EngineImeState> = readOnMainThread {
        states.toList().also { states.clear() }
    }

    fun closeSession(): Unit {
        val released = CountDownLatch(1)
        engine.discard { released.countDown() }
        assertTrue("editor did not discard", released.await(10, TimeUnit.SECONDS))
        store.destroy()
        root.deleteRecursively()
    }

    override fun onImeState(state: EngineImeState): Unit { states.add(state) }
    override fun onUpdate(update: UiUpdate): Unit {}
    override fun onCaretState(state: CaretState): Unit {}
    override fun onAttachmentId(noteId: String): Unit {}
    override fun onCheckpoint(result: FlushDraftResult, noteId: String): Unit {}
    override fun onFailure(error: EditorSessionException): Unit = throw AssertionError(error)
    override fun onImeReset(): Unit {}
}

internal fun withImePublicationSession(body: (ImePublicationSession) -> Unit): Unit {
    val session = ImePublicationSession()
    try {
        session.openSession()
        body(session)
    } finally { session.closeSession() }
}
