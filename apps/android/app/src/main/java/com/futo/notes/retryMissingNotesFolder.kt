package com.futo.notes

import androidx.lifecycle.lifecycleScope
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.RunningStorageSwitch
import com.futo.notes.storage.StorageMode
import com.futo.notes.ui.showToast
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

internal enum class MissingFolderRetryOutcome { Stay, ConfirmDraftDiscard, Restart }

internal suspend fun retryMissingNotesFolder(
    prepareFolder: suspend () -> Boolean,
    saveEdits: suspend () -> Boolean,
): MissingFolderRetryOutcome {
    if (!prepareFolder()) return MissingFolderRetryOutcome.Stay
    if (!saveEdits()) return MissingFolderRetryOutcome.ConfirmDraftDiscard
    return MissingFolderRetryOutcome.Restart
}

internal fun MainActivity.requestMissingFolderRetry(
    root: File,
    mayCreate: Boolean = false,
    discardUnsavedEdit: Boolean = false,
): Unit {
    if (storageSwitching.value || pendingDraftDiscard.value != null) return
    val current = store.value
    val manager = SyncManager.currentProcessSyncManager()
    val app = applicationContext
    storageSwitchMessage.value = "storage.android.openingNotes"
    storageSwitching.value = true
    val deviceStorage = currentMode() == StorageMode.DEVICE
    RunningStorageSwitch.job = (manager?.scope ?: lifecycleScope).launch {
        var restarting = false
        var refusedByOwner = false
        try {
            manager?.halting?.join()
            current?.beginStorageMigrationWhenIdle()
            when (retryMissingNotesFolder(
                prepareFolder = {
                    withContext(Dispatchers.IO) {
                        // The folder that went missing can come back as another build's (a
                        // production mark at the same path): checked on every try, before anything
                        // is written there (M3).
                        if (deviceStorage && NotesStorage.folderOwnerRefusal(root) != null) {
                            refusedByOwner = true
                            false
                        } else {
                            CrashReportQueue.prepareVaultWithCrashQueue(app.noBackupFilesDir, root, mayCreate)
                        }
                    }
                },
                saveEdits = {
                    discardUnsavedEdit || current?.flushDraftsForVaultHandoff(allowMissingFolderDrafts = true) != false
                },
            )) {
                MissingFolderRetryOutcome.Stay -> {
                    if (refusedByOwner) {
                        showToast(app, localization.localizedText("storage.android.folderOtherBuild"), long = true)
                    } else if (mayCreate && current != null) {
                        showToast(app, localization.localizedText("storage.android.folderUnavailable"), long = true)
                    }
                    return@launch
                }
                MissingFolderRetryOutcome.ConfirmDraftDiscard -> {
                    pendingDraftDiscard.value = { requestMissingFolderRetry(root, mayCreate, discardUnsavedEdit = true) }
                }
                MissingFolderRetryOutcome.Restart -> {
                    restarting = true
                    restartApp(app)
                }
            }
        } finally {
            if (!restarting) {
                current?.resumeAfterStorageMigrationFailure()
                storageSwitching.value = false
            }
        }
    }
}
