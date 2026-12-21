package com.futo.notes.textfirst

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.futo_notes_ffi.EditorInlineFormat

class TextFirstImePublicationTest {
    @Test fun boldAcceptsMarkedTextOnce(): Unit = withImePublicationSession { session ->
        val revision = session.onEditorThread { engine ->
            session.connection.setComposingRegion(6, 10)
            session.connection.setComposingText("better", 1)
            session.connection.setSelection(8, 8)
            engine.toggleToolbarFormat(EditorInlineFormat.BOLD)
            engine.rev
        }
        session.onEditorThread { engine ->
            assertEquals(revision + 1uL, engine.rev)
            assertEquals("alpha **better** gamma", engine.session!!.sourceText())
            assertEquals(8 to 8, engine.selStart to engine.selEnd)
            assertTrue(engine.mirror.overlay == null)
        }
    }

    @Test fun repeatingAMarkedWordDoesNotPublishOrCreateUndo(): Unit = withImePublicationSession { session ->
        session.onEditorThread { session.connection.setComposingRegion(6, 10) }
        session.takeImeStates()
        session.onEditorThread { engine ->
            val overlay = engine.mirror.overlay
            val published = engine.publishedIme
            val sequence = engine.seq
            repeat(3) { session.connection.setComposingRegion(6, 10) }
            assertSame(overlay, engine.mirror.overlay)
            assertSame(published, engine.publishedIme)
            assertEquals(sequence, engine.seq)
            assertEquals("alpha beta gamma", engine.text.toString())
            assertEquals("alpha beta gamma", engine.session!!.sourceText())
            assertEquals(8 to 8, engine.selStart to engine.selEnd)
            assertFalse(engine.session!!.toolbarState().canUndo)
        }
        assertTrue("a repeated mark must send no IME state", session.takeImeStates().isEmpty())
        session.onEditorThread { engine ->
            session.connection.finishComposingText()
            assertFalse(engine.session!!.toolbarState().canUndo)
            assertEquals(8 to 8, engine.selStart to engine.selEnd)
        }
    }

    @Test fun movingAMarkedWordPublishesOnlyItsFinalSpan(): Unit = withImePublicationSession { session ->
        session.onEditorThread { session.connection.setComposingRegion(6, 10) }
        session.takeImeStates()
        session.onEditorThread { engine ->
            session.connection.setComposingRegion(11, 16)
            assertEquals("alpha beta gamma", engine.session!!.sourceText())
            assertEquals(8 to 8, engine.selStart to engine.selEnd)
        }
        val state = session.takeImeStates().single()
        assertEquals(11 to 16, state.composingStart to state.composingEnd)
        assertEquals(8 to 8, state.selectionStart to state.selectionEnd)
    }

    @Test fun repeatingAnEditedSpanUsesItsMarkedLength(): Unit = withImePublicationSession { session ->
        session.onEditorThread {
            session.connection.setComposingRegion(6, 10)
            session.connection.setComposingText("better", 1)
        }
        session.takeImeStates()
        session.onEditorThread { engine ->
            val overlay = engine.mirror.overlay
            session.connection.setComposingRegion(12, 6)
            assertSame(overlay, engine.mirror.overlay)
            assertEquals("alpha better gamma", engine.text.toString())
            assertEquals("alpha beta gamma", engine.session!!.sourceText())
        }
        assertTrue(session.takeImeStates().isEmpty())
    }

    @Test fun batchedSelectionPublishesOnlyTheFinalKeyboardState(): Unit = withImePublicationSession { session ->
        val connection = session.connection
        session.onEditorThread {
            connection.beginBatchEdit()
            connection.setSelection(6, 10)
            connection.setComposingRegion(6, 10)
            connection.endBatchEdit()
        }
        val marked = session.takeImeStates().single()
        assertEquals(6 to 10, marked.composingStart to marked.composingEnd)
        session.onEditorThread { connection.finishComposingText() }
        session.takeImeStates()
        session.onEditorThread {
            connection.beginBatchEdit()
            connection.setSelection(6, 10)
            connection.deleteSurroundingText(1, 0)
            connection.endBatchEdit()
        }
        val deleted = session.takeImeStates().single()
        assertEquals(6 to 6, deleted.selectionStart to deleted.selectionEnd)
    }

    @Test fun composingOverABatchedSelectionPublishesOnlyTheMarkedWord(): Unit = withImePublicationSession { session ->
        session.onEditorThread {
            session.connection.beginBatchEdit()
            session.connection.setSelection(6, 10)
            session.connection.setComposingText("better", 1)
            session.connection.endBatchEdit()
        }
        val state = session.takeImeStates().single()
        assertEquals(6 to 12, state.composingStart to state.composingEnd)
        assertEquals(12 to 12, state.selectionStart to state.selectionEnd)
    }

    @Test fun composingTextWithZeroCursorPositionPublishesOnlyTheMarkedStart(): Unit = withImePublicationSession { session ->
        session.onEditorThread { session.connection.setComposingRegion(6, 10) }
        session.takeImeStates()
        session.onEditorThread { engine ->
            val before = engine.seq
            session.connection.setComposingText("better", 0)
            assertEquals(before + 1, engine.seq)
        }
        val state = session.takeImeStates().single()
        assertEquals(6 to 12, state.composingStart to state.composingEnd)
        assertEquals(6 to 6, state.selectionStart to state.selectionEnd)
        assertEquals(6 to 6, session.onEditorThread { it.selStart to it.selEnd })
    }

    @Test fun aCorrectionAndItsPairKeyPublishOnce(): Unit = withImePublicationSession { session ->
        session.onEditorThread { session.connection.setComposingRegion(6, 10) }
        session.takeImeStates()
        session.onEditorThread { session.connection.commitText("better*", 1) }
        assertFinalCommittedState(session)
    }

    @Test fun composingAfterSelectAllPublishesOnlyTheUpdatedWord(): Unit = withImePublicationSession { session ->
        session.onEditorThread {
            session.connection.setComposingRegion(6, 10)
            session.connection.beginBatchEdit()
            session.connection.performContextMenuAction(android.R.id.selectAll)
        }
        session.takeImeStates()
        session.onEditorThread {
            session.connection.setComposingText("better", 1)
            session.connection.endBatchEdit()
        }
        val state = session.takeImeStates().single()
        assertEquals(6 to 12, state.composingStart to state.composingEnd)
        assertEquals(12 to 12, state.selectionStart to state.selectionEnd)
        assertEquals("alpha better gamma", session.onEditorThread { it.text.toString() })
    }

    @Test fun aKeyThatCommitsAMarkPublishesOnce(): Unit = withImePublicationSession { session ->
        session.onEditorThread { session.connection.setComposingRegion(6, 10) }
        session.takeImeStates()
        session.onEditorThread { session.connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL)) }
        assertFinalCommittedState(session)
    }

    @Test fun aSelectionLeavingAMarkPublishesOnce(): Unit = withImePublicationSession { session ->
        session.onEditorThread { session.connection.setComposingRegion(6, 10) }
        session.takeImeStates()
        session.onEditorThread { session.connection.setSelection(14, 14) }
        assertFinalCommittedState(session)
    }

    private fun assertFinalCommittedState(session: ImePublicationSession): Unit {
        val state = session.takeImeStates().single()
        assertSame(session.engine.publishedIme, state)
        assertEquals(-1 to -1, state.composingStart to state.composingEnd)
        assertEquals(session.onEditorThread { it.selStart to it.selEnd }, state.selectionStart to state.selectionEnd)
    }
}
