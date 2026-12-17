package com.futo.notes

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.StorageMigrationGate
import uniffi.futo_notes_ffi.FlushDisposition
import uniffi.futo_notes_ffi.NoteException
import uniffi.futo_notes_ffi.NoteMutation
import uniffi.futo_notes_ffi.NoteSortOrder
import uniffi.futo_notes_ffi.NoteStore
import uniffi.futo_notes_ffi.NoteMetadata
import uniffi.futo_notes_ffi.SearchHit
import uniffi.futo_notes_ffi.SyncSummary
import java.io.File

/** Budget handed to the engine's bounded search-readiness wait
 *  (`NoteStore.waitUntilSearchReady`) — the 200×25ms this shell's former poll
 *  loop allowed. */
internal const val SEARCH_READY_TIMEOUT_MS: ULong = 5_000uL

/**
 * Reactive shell around the Rust note domain (`NoteStore`, UniFFI) — the exact
 * counterpart of the iOS `NotesStore.swift`. ALL business logic (filename/tag
 * rules, scan/preview, CRUD, folder ops) lives in `futo-notes-model` and is
 * reached through `core`; this class only holds Compose state and seeds.
 */
class NotesStore(
    notesRoot: File,
    private val searchIndex: File,
    initialSortOrder: NoteSortOrder = NoteSortPreference.DEFAULT,
    /** A folder the user chose, opened in place (`NoteStore.adopted`). */
    private val adopted: Boolean = false,
    /** A Device folder: the one place another app can swap a production install's folder in,
     *  so a dev build's reset and editor saves ask the owner rule first (`NoteStore.setFolderOwner`). */
    private val guardsFolderOwner: Boolean = false,
) {
    var notes by mutableStateOf<List<NoteItem>>(emptyList())
        private set
    var folders by mutableStateOf<List<String>>(emptyList())
        private set
    var hasBootstrapped by mutableStateOf(false)
        private set
    var sortOrder by mutableStateOf(initialSortOrder)
        private set

    var rootMissing by mutableStateOf(false)
        private set

    internal var onRootMissing: (() -> Unit)? = null

    /**
     * Asked off-main before a return to the app reads the folder again: false when
     * this build may no longer open it (a production mark appeared where a dev
     * build's folder was, M3). The folder then counts as unavailable until relaunch,
     * and nothing is read, saved or synced there.
     */
    internal var mayStillOpenRoot: (() -> Boolean)? = null

    internal fun markRootMissing(): Unit {
        if (rootMissing) return
        rootMissing = true
        onRootMissing?.invoke()
    }

    val rootPath: String = notesRoot.absolutePath

    /** Invoked after every local mutation (write/create/delete/rename/move/
     *  createFolder) that touches the vault on disk. The Activity wires this to
     *  [SyncManager.noteChanged] so a connected live session debounces and
     *  auto-pushes the edit to peers. Mirrors the iOS `NotesStore.onLocalChange`. */
    var onLocalChange: (() -> Unit)? = null

    /** Persists a sort order once Rust and the list have both taken it. */
    var onSortOrderChanged: ((NoteSortOrder) -> Unit)? = null

    /** When true, mutations do NOT signal [onLocalChange] — set by the full-
     *  reset flow so the bulk wipe can't trigger an auto-push mid-delete
     *  [settings.md:43]. Mirrors desktop `resetAllNotes` pausing auto-sync. */
    var suppressAutoPush = false
    private var resetting = false
    @Volatile private var vaultEpoch = 0L
    private val mutationGate = Mutex()

    // Keep the committed projection inside the same admission as its I/O.
    internal suspend fun <T> runMutationTransaction(transaction: suspend () -> T): T {
        val epoch = vaultEpoch
        return com.futo.notes.runMutationTransaction {
            mutationGate.withLock {
                check(!resetting && epoch == vaultEpoch) { "Vault mutation was retired by reset" }
                transaction()
            }
        }
    }

    /** The Rust-owned vault — the single source of truth for the rules.
     *
     *  LAZY ON PURPOSE: the Rust ctor does no I/O, but the *first* FFI touch
     *  triggers JNA's one-time `libfuto_notes_ffi.so` load (a disk read). Making
     *  `core` lazy defers that load to the first access — and every access is
     *  inside `withContext(Dispatchers.IO)`, so the native-lib load lands off the
     *  main thread instead of in the field initializer during `onCreate`. Mirrors
     *  the iOS `NoteVault` actor (the handle only ever lives off-main). The
     *  Rust panic hook goes in first, on the same off-main touch. */
    internal val core: NoteStore by lazy {
        CrashReporter.installRustPanicHook()
        (if (adopted) NoteStore.adopted(rootPath) else NoteStore(rootPath)).also { store ->
            // A production build is never refused, so it installs none (like the sync client's guard).
            if (guardsFolderOwner && NotesStorage.isDevBuild) {
                store.setFolderOwner(
                    BuildConfig.APPLICATION_ID,
                    NotesStorage.defaultDeviceRoot(NotesStorage.isDevBuild).absolutePath,
                )
            }
        }
    }

    /** Serializes every vault-root access, including image writes, with migration. */
    internal val storageMigrationGate = StorageMigrationGate(editorSavesPaused = {
        rootMissing && !savingReturnedFolderDrafts
    })
    @Volatile internal var savingReturnedFolderDrafts = false
    /** Live native sessions own their drafts; migration drains them on their
     * editor threads before touching the vault. Registered on the main thread. */
    internal val nativeEditorDrafts = mutableMapOf<Any, NativeEditorDraft>()
    val isVaultMigrationStarted: Boolean
        get() = storageMigrationGate.isMigrationStarted

    /** Owns the background scan + every FFI mutation. State writes hop back to
     *  [Dispatchers.Main.immediate] (this scope's dispatcher) so Compose state is
     *  only ever touched on the main thread — same discipline as [SyncManager]. */
    internal val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _localTreeChanges = MutableSharedFlow<SyncSummary>(extraBufferCapacity = 1)
    private var localTreeChangeTail: Job? = null
    private var foregroundRescan: Job? = null
    internal var localTreeRetry = LocalTreeRetry()

    /** Completed sync cycles, emitted after their exact list mutation is applied. */
    val localTreeChanges = _localTreeChanges.asSharedFlow()

    internal val bootstrapFailure = scope.async {
        try {
            bootstrapVault()
            null
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            e
        }
    }

    private suspend fun bootstrapVault(): Unit {
        val epoch = vaultEpoch
        val order = sortOrder
        val bootstrap = withCore { core.bootstrap(searchIndex.absolutePath, order) }
        applySnapshot(bootstrap.snapshot.notes, bootstrap.snapshot.folders, epoch)
        hasBootstrapped = true
        bootstrap.warnings.forEach {
            android.util.Log.w("NotesStore", "local-note bootstrap: $it")
        }
        if (BuildConfig.DEBUG) {
            android.util.Log.i("FutoStartup", "initial scan complete: ${notes.size} notes")
        }
    }

    // Fair lock on the store's own scope: picks reach Rust, the shell and the
    // preference in tap order, and leaving the list can't cancel one mid-flight.
    private val sortOrderMutex = Mutex()

    fun selectSortOrder(order: NoteSortOrder) {
        scope.launch {
            sortOrderMutex.withLock {
                if (order == sortOrder) return@withLock
                val epoch = vaultEpoch
                try {
                    val snapshot = withCore { core.setSortOrder(order) }
                    sortOrder = order
                    onSortOrderChanged?.invoke(order)
                    applySnapshot(snapshot.notes, snapshot.folders, epoch)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    android.util.Log.w("NotesStore", "sort order change failed", e)
                }
            }
        }
    }

    /** A missing note reads as empty; null means the note exists but cannot be
     *  read (bytes that are not UTF-8), so it must never open as a blank page. */
    suspend fun read(id: String): String? =
        try {
            withCore { core.read(id) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            android.util.Log.e("NotesStore", "read note failed for $id", e)
            null
        }
    suspend fun readIfExists(id: String): String? = withCore { core.readIfExists(id) }

    /** Save an editor image and consume its filename while holding the same
     * migration gate as note workflows. The consumer is part of the operation:
     * migration cannot begin until native document insertion is confirmed.
     *
     * [deleteImageOnFailure] removes the file [save] just wrote when
     * [useSavedImage] fails or is canceled (F8) — see its doc for why. */
    suspend fun saveImageIntoVault(
        save: (File) -> String?,
        useSavedImage: suspend (String) -> Unit,
    ): String? =
        try {
            withVaultAccess {
                val filename = save(File(rootPath))
                if (filename != null) {
                    deleteImageOnFailure(File(rootPath, filename)) { useSavedImage(filename) }
                }
                filename
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            android.util.Log.e("NotesStore", "image save failed", e)
            null
        }

    /** Commits editors run after their screen has already left (main thread only). */
    internal val editorLeaves = mutableSetOf<Job>()

    /** Native mutation tokens are retired together before a full reset. */
    internal val editorDraftOwnership = EditorDraftOwnership()

    /** Full reset's owner check, asked before any reset step that changes state: a dev
     *  build refused a production install's folder throws [FullResetRefused], with sync,
     *  its password and every file as they were. */
    suspend fun checkReset() = withContext(Dispatchers.IO) {
        try {
            core.checkReset()
        } catch (e: NoteException.ResetRefused) {
            throw FullResetRefused(e.reason)
        }
    }

    /** Full reset [settings.md:43]: clear the vault's FUTO-owned data. Parity model: desktop `resetAllNotes`
     *  (src/app/resetAllNotes.ts). Callers ask [checkReset] first, pause sync + set
     *  [suppressAutoPush] for the duration and disconnect sync afterwards. */
    suspend fun deleteAll(disconnectSync: suspend () -> Unit) {
        storageMigrationGate.beginMigration()
        editorDraftOwnership.reset()
        resetting = true
        vaultEpoch++
        var completed = false
        var refused = false
        try {
            disconnectSync()
            localTreeChangeTail?.join()
            mutationGate.withLock {
                try {
                    withContext(Dispatchers.IO) { storageMigrationGate.runMigration { core.reset() } }
                } catch (e: NoteException.ResetRefused) {
                    // The folder is another build's now: read nothing of it into this list.
                    refused = true
                    throw e
                } catch (e: Exception) {
                    // An incomplete reset removed what it could: list what survived.
                    // Not applySnapshot, which ignores a projection while resetting.
                    val survivors = withContext(Dispatchers.IO) {
                        storageMigrationGate.runMigration { core.scan() }
                    }
                    showSnapshot(survivors.notes, survivors.folders)
                    throw e
                }
                notes = emptyList()
                folders = emptyList()
                completed = true
            }
        } finally {
            resetting = false
            storageMigrationGate.resume()
            if (!completed && !refused) rescanForeground()
        }
    }

    /** Project exactly the files a sync cycle reported. Rust rechecks their
     *  final filesystem state and returns canonical row positions/folders, so
     *  this path needs neither a full vault scan nor a shell-side comparator. */
    fun localTreeChanged(summary: SyncSummary) {
        projectLocalTreeChange(summary, observedOnDisk = false)
    }

    /**
     * Re-read the vault on a return to the app. Android has no watcher, so this
     * is how another app's edits, adds and deletes reach the list and the open
     * editor (#188). Off-main and never gating the shell (M1). A gone folder
     * sets [rootMissing] until the process is relaunched.
     */
    fun rescanForeground(): Unit {
        if (resetting || rootMissing || !hasBootstrapped || foregroundRescan?.isActive == true) return
        val epoch = vaultEpoch
        foregroundRescan = scope.launch {
            val scanned = try {
                if (withContext(Dispatchers.IO) { mayStillOpenRoot?.invoke() } == false) {
                    markRootMissing()
                    return@launch
                }
                withCore { core.scan() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                android.util.Log.w("NotesStore", "foreground rescan failed", e)
                return@launch
            }
            if (resetting || epoch != vaultEpoch || rootMissing) return@launch
            buildRescanSummary(notes, folders, scanned)
                ?.let { projectLocalTreeChange(it, observedOnDisk = true) }
        }
    }

    /** [observedOnDisk]: another app's change, found by [rescanForeground], so
     *  Rust projects the folder as it is (`refreshDiskChanges`) rather than
     *  pruning folders a deleted note left empty, which only the sync pull that
     *  did the delete may do. */
    private fun projectLocalTreeChange(
        summary: SyncSummary,
        observedOnDisk: Boolean,
    ): Unit {
        if (resetting || rootMissing) return
        val epoch = vaultEpoch
        val previous = localTreeChangeTail
        localTreeChangeTail = scope.launch {
            previous?.join()
            projectLocalTree(
                retry = localTreeRetry,
                active = { !resetting && !rootMissing && epoch == vaultEpoch },
                refresh = {
                    withCore {
                        if (observedOnDisk) {
                            core.refreshDiskChanges(summary.updatedIds, summary.deletedIds)
                        } else {
                            core.refreshExternalChanges(summary.updatedIds, summary.deletedIds, summary.renamed)
                        }
                    }
                },
                apply = ::applyMutation,
                rebuild = {
                    val snapshot = withCore {
                        core.rescan()
                        core.scan()
                    }
                    applySnapshot(snapshot.notes, snapshot.folders, epoch)
                },
                emit = { _localTreeChanges.emit(summary) },
                log = { message, error -> android.util.Log.e("NotesStore", message, error) },
            )
        }
    }

    /** The engine owns the bounded readiness wait; a timeout returns an empty
     *  result while the self-healing index continues in the background. */
    suspend fun search(query: String, limit: UInt = 50u): List<SearchHit> =
        withContext(Dispatchers.IO) {
            if (core.waitUntilSearchReady(SEARCH_READY_TIMEOUT_MS)) {
                core.search(query, limit)
            } else {
                emptyList()
            }
        }

    internal fun signalLocalChange() {
        if (!suppressAutoPush) onLocalChange?.invoke()
    }

    private suspend fun <T> withVaultAccess(block: suspend () -> T): T {
        val admittedEpoch = vaultEpoch
        return try {
            withContext(Dispatchers.IO) {
                storageMigrationGate.runAccess {
                    check(admittedEpoch == vaultEpoch) { "Vault work was retired by reset" }
                    block()
                }
            }
        } catch (e: NoteException.VaultRootMissing) {
            withContext(Dispatchers.Main.immediate) { markRootMissing() }
            throw e
        }
    }

    internal suspend fun <T> withCore(block: () -> T): T = withVaultAccess(block)

    /** Immediate child folders of `folder` ("" = root). */
    fun subfolders(of: String): List<String> = immediateSubfolders(folders, of)

    /** Notes whose parent folder is exactly `folder`. */
    fun notesIn(folder: String): List<NoteItem> = notes.filter { it.folder == folder }

    private fun applySnapshot(metadata: List<NoteMetadata>, folderPaths: List<String>, epoch: Long) {
        if (resetting || epoch != vaultEpoch) return
        showSnapshot(metadata, folderPaths)
    }

    private fun showSnapshot(metadata: List<NoteMetadata>, folderPaths: List<String>) {
        notes = metadata.map { it.toItem() }
        folders = folderPaths
    }

    /** Positions are post-removal; clamp them against a stale shell cache. */
    internal fun applyMutation(mutation: NoteMutation) {
        if (resetting) return
        val affected = mutation.removed.toSet() + mutation.upserted.map { it.note.id }
        val next = notes.filterNot { it.id in affected }.toMutableList()
        mutation.upserted.forEach { entry ->
            val position = entry.position.toInt().coerceIn(0, next.size)
            next.add(position, entry.note.toItem())
        }
        notes = next
        folders = mutation.folders
        mutation.warnings.forEach {
            android.util.Log.w("NotesStore", "local-note mutation: $it")
        }
    }

    private fun NoteMetadata.toItem() =
        NoteItem(id, title, folder, modifiedMs, preview, richPreview, tags)
}

/** [NotesStore.checkReset]'s refusal: nothing was removed or disconnected. The wipe's own
 *  refusal, after sync was stopped, stays a `NoteException.ResetRefused`: a plain failure. */
class FullResetRefused(reason: String) : Exception(reason)
