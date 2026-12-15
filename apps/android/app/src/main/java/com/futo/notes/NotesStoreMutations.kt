package com.futo.notes

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import uniffi.futo_notes_ffi.NoteMutation
import uniffi.futo_notes_ffi.NoteException

/** Write one note and consume the complete committed mutation. */
suspend fun NotesStore.write(id: String, content: String, ownerToken: Long? = null): NoteMutationOutcome<Unit> =
    try {
        check(ownerToken == null || editorDraftOwnership.owns(ownerToken)) { "Editor was retired by reset" }
        runMutationTransaction {
            val mutation = withCore { core.write(id, content) }
            applyMutation(mutation)
            signalLocalChange()
            NoteMutationOutcome.Committed(Unit)
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "write failed for $id", e)
        NoteMutationOutcome.Failed
    }

/** Create one note and report an explicit outcome, like every other note
 *  mutation here. It used to return `String?`, which the FAB consumed as
 *  `?.let { open(it) }` — so ANY failure (a Rust `NoteError`, a poisoned
 *  vault-mutation lock, storage paused for migration) left the user looking
 *  at an unchanged list with no note, no editor, and no message. That is
 *  exactly what github#13 reports ("nothing visible happens"), and it is
 *  also why the report carries no evidence: only logcat knew. The failure is
 *  now surfaced the way New Folder's already is. */
suspend fun NotesStore.createNote(title: String, folder: String = ""): NoteMutationOutcome<String> =
    try {
        runMutationTransaction {
            val mutation = withCore { core.createNote(title, folder, "") }
            applyMutation(mutation)
            val createdId = mutation.finalId ?: title
            signalLocalChange()
            NoteMutationOutcome.Committed(createdId)
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "createNote failed in folder '$folder'", e)
        NoteMutationOutcome.Failed
    }

suspend fun NotesStore.delete(id: String, ownerToken: Long? = null): NoteMutationOutcome<Unit> {
    if (ownerToken != null && !editorDraftOwnership.owns(ownerToken)) return NoteMutationOutcome.Failed
    currentCoroutineContext().ensureActive()
    return try {
        runMutationTransaction {
            val mutation = withCore { core.delete(id) }
            applyMutation(mutation)
            signalLocalChange()
            NoteMutationOutcome.Committed(Unit)
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "delete failed", e)
        NoteMutationOutcome.Failed
    }
}

suspend fun NotesStore.rename(oldId: String, newId: String, ownerToken: Long? = null): NoteMutationOutcome<CommittedNote> =
    commitNoteRename(oldId, ownerToken) { apply ->
        runMutationTransaction { apply(withCore { core.rename(oldId, newId) }) }
    }

internal suspend fun NotesStore.renameForVaultHandoff(
    oldId: String,
    newId: String,
    ownerToken: Long,
): NoteMutationOutcome<CommittedNote> {
    check(isVaultMigrationStarted) { "Vault handoff rename requires the migration gate" }
    return commitNoteRename(oldId, ownerToken) { apply ->
        storageMigrationGate.runMigration {
            apply(withContext(Dispatchers.IO) { core.rename(oldId, newId) })
        }
    }
}

private suspend fun NotesStore.commitNoteRename(
    oldId: String,
    ownerToken: Long?,
    rename: suspend ((NoteMutation) -> NoteMutationOutcome<CommittedNote>) -> NoteMutationOutcome<CommittedNote>,
): NoteMutationOutcome<CommittedNote> {
    if (!storageMigrationGate.canSaveEditorDraft() || ownerToken != null && !editorDraftOwnership.owns(ownerToken)) return NoteMutationOutcome.Failed
    currentCoroutineContext().ensureActive()
    return try {
        rename { mutation ->
            applyMutation(mutation)
            signalLocalChange()
            NoteMutationOutcome.Committed(CommittedNote(mutation.finalId ?: oldId, mutation.finalBody))
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        if (e is NoteException.VaultRootMissing) markRootMissing()
        android.util.Log.e("NotesStore", "rename failed", e)
        NoteMutationOutcome.Failed
    }
}

suspend fun NotesStore.moveNote(
    id: String,
    toFolder: String,
    ownerToken: Long? = null,
): NoteMutationOutcome<CommittedNote> {
    if (ownerToken != null && !editorDraftOwnership.owns(ownerToken)) return NoteMutationOutcome.Failed
    currentCoroutineContext().ensureActive()
    return try {
        runMutationTransaction {
            val mutation = withCore { core.moveNote(id, toFolder) }
            val finalId = mutation.finalId ?: id
            applyMutation(mutation)
            signalLocalChange()
            NoteMutationOutcome.Committed(CommittedNote(finalId, mutation.finalBody))
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "moveNote failed", e)
        NoteMutationOutcome.Failed
    }
}

suspend fun NotesStore.createFolder(path: String): NoteMutationOutcome<Unit> =
    try {
        runMutationTransaction {
            val mutation = withCore { core.createFolder(path) }
            applyMutation(mutation)
            signalLocalChange()
            NoteMutationOutcome.Committed(Unit)
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "createFolder failed", e)
        NoteMutationOutcome.Failed
    }

suspend fun NotesStore.renameFolder(from: String, to: String): String? =
    try {
        runMutationTransaction {
            val mutation = withCore { core.renameFolder(from, to) }
            applyMutation(mutation)
            signalLocalChange()
            mutation.finalFolder ?: to
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "renameFolder failed $from -> $to", e)
        null
    }

suspend fun NotesStore.moveFolder(from: String, destinationParent: String): String? =
    try {
        runMutationTransaction {
            val mutation = withCore { core.moveFolder(from, destinationParent) }
            applyMutation(mutation)
            signalLocalChange()
            mutation.finalFolder ?: from
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e(
            "NotesStore",
            "moveFolder failed $from -> $destinationParent",
            e,
        )
        null
    }

/** MOVE-UP folder delete (Tauri parity, [list.md]): notes under
 *  [path] move to the parent (Rust bails atomically — if ANY move fails
 *  nothing is deleted), wikilinks are relinked, then the folder tree goes.
 *  Returns the ids the mutation listed (the moved notes' final ids, plus any
 *  note whose links it rewrote), or null when the FFI rejected the delete
 *  (the folder is left intact). */
suspend fun NotesStore.deleteFolderKeepingNotes(path: String): List<String>? =
    try {
        runMutationTransaction {
            val mutation = withCore { core.deleteFolder(path) }
            applyMutation(mutation)
            signalLocalChange()
            mutation.upserted.map { it.note.id }
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "deleteFolder failed for $path", e)
        null
    }

/** Permanently deletes every note under [path] (subfolders included), then the folder;
 *  other files move up as in [deleteFolderKeepingNotes]. True once the lists have it. */
suspend fun NotesStore.deleteFolderAndNotes(path: String): Boolean =
    try {
        runMutationTransaction {
            val mutation = withCore { core.deleteFolderAndNotes(path) }
            applyMutation(mutation)
            signalLocalChange()
            true
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        android.util.Log.e("NotesStore", "deleteFolderAndNotes failed for $path", e)
        false
    }
