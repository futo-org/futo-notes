package com.futo.notes

import android.content.Context
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.StorageAdoptionFailure
import com.futo.notes.storage.StorageAdoptionOutcome
import com.futo.notes.storage.StorageAdoptionSteps
import com.futo.notes.storage.StorageMigrationJournal
import com.futo.notes.storage.StorageMode
import com.futo.notes.storage.adoptExistingVault
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.futo_notes_ffi.NoteStore
import uniffi.futo_notes_ffi.VaultDestinationState

internal class StorageFolderHandoff(
    private val context: Context,
    private val journal: StorageMigrationJournal,
    private val choice: StorageFolderChoice,
) {
    suspend fun saveFolderChoice(
        manager: SyncManager?,
        previousRoot: File?,
        requiresExistingFolder: Boolean = false,
        flushDrafts: suspend () -> Boolean = { true },
        discardUnsavedEdit: Boolean = false,
    ): StorageAdoptionOutcome = adoptExistingVault(
        StorageAdoptionSteps(
            flushDrafts = flushDrafts,
            drainSync = { prepareSourceHandoff(manager, previousRoot) },
            validateDestination = { mayCreate ->
                validateFolderDestination(previousRoot, mayCreate && !requiresExistingFolder)
            },
            clearJournal = { withContext(Dispatchers.IO) { journal.clear().isSuccess } },
            commitPreference = {
                NotesStorage.commitStorageFolderChoice(
                    context.getSharedPreferences(Prefs.FILE, Context.MODE_PRIVATE),
                    choice.mode,
                    choice.chosenFolder,
                )
            },
            endSync = { manager?.endForFolderSwitch() },
        ),
        discardUnsavedEdit = discardUnsavedEdit,
    )

    private fun validateFolderDestination(
        previousRoot: File?,
        mayCreate: Boolean,
    ): StorageAdoptionFailure? {
        if (choice.mode == StorageMode.DEVICE && !NotesStorage.hasDeviceAccess()) {
            return StorageAdoptionFailure.DESTINATION_UNAVAILABLE
        }
        return previousRoot?.let { NoteStore.adopted(it.absolutePath) }.use { source ->
            if (source?.inspectVaultDestination(choice.root.absolutePath)?.state == VaultDestinationState.NESTED) {
                return StorageAdoptionFailure.DESTINATION_NESTED
            }
            // Whatever reached here (a stale preference, a test hook), a folder a dev build must
            // not open is never opened (M3), and nothing is created or probed in it first.
            if (choice.mode == StorageMode.DEVICE && NotesStorage.folderOwnerRefusal(choice.root) != null) {
                return StorageAdoptionFailure.DESTINATION_OTHER_BUILD
            }
            if (!choice.prepareFolder(context.noBackupFilesDir, mayCreate)) {
                return StorageAdoptionFailure.DESTINATION_UNAVAILABLE
            }
            null
        }
    }

    private suspend fun prepareSourceHandoff(manager: SyncManager?, previousRoot: File?): Boolean {
        if (!drainFolderSync(manager)) return false
        if (previousRoot == null) return true
        return try {
            withContext(Dispatchers.IO) {
                CrashReportQueue.settleVaultReports(context.noBackupFilesDir, previousRoot) {
                    NoteStore.adopted(previousRoot.absolutePath).use { source ->
                        CrashReportQueue.promoteVaultReports(context.noBackupFilesDir, previousRoot, source)
                    }
                }
            }
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            android.util.Log.e("FutoStorage", "Storage handoff could not discard raw crash reports", e)
            false
        }
    }
}

internal data class StorageFolderChoice(
    val mode: StorageMode,
    val chosenFolder: File?,
    val root: File,
) {
    val mayCreate: Boolean get() = chosenFolder == null

    fun prepareFolder(noBackupFilesDir: File, allowCreation: Boolean = true): Boolean =
        CrashReportQueue.prepareVaultWithCrashQueue(noBackupFilesDir, root, mayCreate && allowCreation)

    fun isCurrentAppStorage(currentMode: StorageMode, currentRoot: File?): Boolean =
        mode == StorageMode.APP && currentMode == StorageMode.APP && chosenFolder == null &&
            root.absolutePath == currentRoot?.absolutePath
}

private suspend fun drainFolderSync(manager: SyncManager?): Boolean = try {
    manager?.drainForFolderHandoff()
    true
} catch (e: CancellationException) {
    throw e
} catch (e: Exception) {
    android.util.Log.e("FutoStorage", "Storage handoff could not drain sync", e)
    false
}
