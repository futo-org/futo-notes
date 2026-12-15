package com.futo.notes.textfirst

import com.futo.notes.NotesStore
import com.futo.notes.rename
import com.futo.notes.renameForVaultHandoff
import com.futo.notes.ui.EditorTitleCommit
import com.futo.notes.ui.commitEditorTitleSnapshot
import com.futo.notes.ui.editorTitleTarget

internal data class TextFirstTitleEdit(val noteId: String, val title: String, val ownerToken: Long)

internal suspend fun commitTextFirstTitle(
    store: NotesStore,
    edit: TextFirstTitleEdit,
    forMigration: Boolean,
): EditorTitleCommit {
    val targetId = editorTitleTarget(edit.noteId, edit.title, store.notes.map { it.id })
    return commitEditorTitleSnapshot(edit.noteId, targetId) { from, to ->
        if (forMigration) store.renameForVaultHandoff(from, to, edit.ownerToken)
        else store.rename(from, to, ownerToken = edit.ownerToken)
    }
}
