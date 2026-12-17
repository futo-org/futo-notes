package com.futo.notes

import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.RunningStorageSwitch
import com.futo.notes.storage.StorageAdoptionOutcome
import com.futo.notes.storage.storageAdoptionFailureMessage
import com.futo.notes.storage.StorageMode
import com.futo.notes.sync.announceDeviceIdentity
import com.futo.notes.sync.hosted.HostedStoreBilling
import com.futo.notes.sync.hosted.HostedSyncBuild
import com.futo.notes.sync.hosted.hostedSetupForVault
import com.futo.notes.ui.MissingFolderScreen
import com.futo.notes.ui.StorageOnboarding
import com.futo.notes.ui.StorageRegrantScreen
import com.futo.notes.ui.showToast
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.futo_notes_ffi.NoteException

internal fun MainActivity.selectLanguage(store: NotesStore, languageTag: String?) {
    lifecycleScope.launch {
        if (store.checkpointNativeEditors()) {
            appLanguage.select(languageTag)
        } else {
            showToast(
                this@selectLanguage,
                localization.localizedText("settings.language.android.draftSaveFailed"),
                long = true,
            )
        }
    }
}

/**
 * No shell to land in: the first-run storage choice, a lost grant, or a
 * failed recovery. A shell that is still loading is not this.
 */
internal fun MainActivity.hasNoShell(): Boolean =
    showOnboarding.value || showRegrant.value || missingFolder.value != null ||
        storageRecoveryFailure.value != null

/**
 * Leave the lost-grant screen once All-files access is back, whether through
 * Grant access or Android's own Settings. Runs from onResume and from the grant
 * callback, which both fire on that return; the first one opens the vault.
 */
internal fun MainActivity.openVaultIfRegranted() {
    if (!showRegrant.value || !NotesStorage.hasDeviceAccess()) return
    showRegrant.value = false
    openVault()
}

/** The screen with no vault open: a lost grant, a chosen folder gone, or first run. */
@Composable
internal fun MainActivity.NoVaultScreen() {
    val missing = missingFolder.value
    when {
        showRegrant.value -> StorageRegrantScreen(
            folder = NotesStorage.rootFor(this, StorageMode.DEVICE, NotesStorage.isDevBuild),
            onGrant = { requestDeviceAccess { openVaultIfRegranted() } },
            onUseAppStorage = { chooseStorage(StorageMode.APP) },
        )
        missing != null -> MissingFolderScreen(
            folder = missing,
            deviceModeSupported = NotesStorage.deviceModeSupported(),
            onTryAgain = { requestMissingFolderRetry(missing) },
            onRequestDeviceAccess = { requestDeviceAccess(it) },
            onChooseFolder = { chooseStorage(StorageMode.DEVICE, it) },
            onUseAppStorage = { chooseStorage(StorageMode.APP) },
            openFailed = vaultOpenFailed.value,
        )
        else -> StorageOnboarding(
            currentMode = null,
            currentDeviceFolder = null,
            deviceModeSupported = NotesStorage.deviceModeSupported(),
            onRequestDeviceAccess = { requestDeviceAccess(it) },
            onChooseApp = { chooseStorage(StorageMode.APP) },
            onChooseFolder = { chooseStorage(StorageMode.DEVICE, it) },
        )
    }
}

/**
 * The missing-folder screen over an open vault whose folder a store call found
 * gone. Over the shell, not instead of it: the open editor keeps its unsaved
 * edit for Try again.
 */
@Composable
internal fun MainActivity.MissingFolderOverlay(store: NotesStore) {
    BackHandler {}
    // The editor underneath keeps focus otherwise: its keyboard stays up and
    // keys still reach the note.
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    LaunchedEffect(Unit) {
        focus.clearFocus(force = true)
        // The note's text view is an Android View, outside Compose's focus.
        currentFocus?.clearFocus()
        keyboard?.hide()
    }
    MissingFolderScreen(
        folder = notesRoot,
        deviceModeSupported = NotesStorage.deviceModeSupported(),
        onTryAgain = { requestMissingFolderRetry(File(store.rootPath)) },
        onRequestDeviceAccess = { requestDeviceAccess(it) },
        onChooseFolder = { adoptExistingStorage(storageFolderChoice(StorageMode.DEVICE, it)) },
        onUseAppStorage = {
            val choice = storageFolderChoice(StorageMode.APP, null)
            if (choice.isCurrentAppStorage(currentMode(), File(store.rootPath))) {
                requestMissingFolderRetry(choice.root, mayCreate = true)
            } else {
                adoptExistingStorage(choice)
            }
        },
    )
}

/**
 * Build the vault-dependent objects for [root] — mirrors what onCreate used
 * to do inline. Touches no disk on the main thread: `NotesStore` is lazy +
 * scans off-main, and search/crash scans run on IO. Makes `store` non-null,
 * which flips setContent from the picker to the shell.
 */
internal fun MainActivity.initVault(choice: StorageFolderChoice, manager: SyncManager): Unit {
    val root = choice.root
    notesRoot = root

    CrashReporter.install(noBackupFilesDir, root, BuildConfig.VERSION_NAME)
    val adopted = !choice.mayCreate

    val s = NotesStore(
        root,
        File(filesDir, "search"),
        NoteSortPreference.read(prefs),
        adopted = adopted,
        guardsFolderOwner = choice.mode == StorageMode.DEVICE,
    )
    if (isSyncInitialized() && sync !== manager) sync.detachActivity(this)
    sync = manager
    manager.vaultOpening = true
    s.onRootMissing = manager::haltForMissingNotesFolder
    manager.guardsDeviceFolder = choice.mode == StorageMode.DEVICE
    if (choice.mode == StorageMode.DEVICE) {
        // A return to the app re-reads the folder: another app may have replaced it with a
        // production one since it was opened (M3).
        val appContext = applicationContext
        val strings = localization
        s.mayStillOpenRoot = {
            val refused = NotesStorage.folderOwnerRefusal(root) != null
            if (refused) {
                lifecycleScope.launch(Dispatchers.Main) {
                    showToast(appContext, strings.localizedText("storage.android.folderOtherBuild"), long = true)
                }
            }
            !refused
        }
    }
    if (s.rootMissing) manager.haltForMissingNotesFolder()
    s.onLocalChange = manager::noteChanged
    s.onSortOrderChanged = { order -> NoteSortPreference.write(prefs, order) }
    store.value = s
    lifecycleScope.launch { finishVaultOpen(s, manager) }

    lifecycleScope.launch(Dispatchers.IO) {
        val crashlogsDir = CrashReportQueue.pendingDirectory(noBackupFilesDir, root)
        var exitsImported = false
        promoteCrashReportsBestEffort {
            s.withCore {
                exitsImported = ProcessExitReports.importNewExits(this@initVault, crashlogsDir, prefs)
                CrashReportQueue.promoteVaultReports(noBackupFilesDir, root, s.core)
            }
        }
        val pending = ProcessExitReports.readyPendingReports(
            CrashReportQueue.loadPendingReports(noBackupFilesDir), exitsImported,
        )
        if (pending.isEmpty()) return@launch
        // Scrubbing took a while and Settings is usable meanwhile: decide on
        // what the user chose last, not on what they had at launch.
        if (!prefs.getBoolean(Prefs.CRASH_ENABLED, true)) return@launch
        if (prefs.getBoolean(Prefs.CRASH_ALWAYS_SEND, false)) {
            CrashReportQueue.sendPendingReports(pending, null)
        } else {
            withContext(Dispatchers.Main) { pendingCrashReports.value = pending }
        }
    }
}

private suspend fun MainActivity.finishVaultOpen(
    storeToOpen: NotesStore,
    manager: SyncManager,
): Unit {
    val failure = storeToOpen.bootstrapFailure.await()
    if (failure != null) {
        manager.haltForMissingNotesFolder()
        manager.detachActivity(this)
        vaultOpenFailed.value = failure !is NoteException.VaultRootMissing
        if (vaultOpenFailed.value) android.util.Log.w("FutoStorage", "Notes folder bootstrap failed", failure)
        missingFolder.value = File(storeToOpen.rootPath)
        store.value = null
        return
    }

    manager.vaultOpening = false
    manager.attachStore(this, storeToOpen::localTreeChanged)
    manager.bindActivity(this, lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED))
    restoreStorePurchases()
    withContext(Dispatchers.IO) { runCatching { announceDeviceIdentity(contentResolver) } }
    if (store.value !== storeToOpen) return
    manager.restoreSession(storeToOpen.rootPath)
    reopenUnsavedRecoveryKey(storeToOpen.rootPath)
}

/**
 * A recovery key shown but not yet confirmed saved — the app was killed on the
 * save screen — brings that screen back at launch, every launch, until it is
 * confirmed. A local read, no network: Rust answers from the secret store.
 * Sync itself is not held back; the vault key is already kept.
 */
private suspend fun MainActivity.reopenUnsavedRecoveryKey(root: String) {
    if (!HostedSyncBuild.isEnabled) return
    val unsaved = withContext(Dispatchers.IO) {
        runCatching { hostedSetupForVault(secure, root).hasUnsavedRecoveryKey() }.getOrDefault(false)
    }
    if (unsaved) unsavedRecoveryKey.value = true
}

/**
 * Hands every store purchase this account holds to the hosted server: on each
 * start, and once the vault first opens. Nothing on `direct`, and nothing
 * until this vault has a signed-in hosted setup.
 */
internal fun MainActivity.restoreStorePurchases() {
    if (!HostedSyncBuild.isEnabled) return
    val root = store.value?.rootPath ?: return
    HostedStoreBilling.onForeground(this) { hostedSetupForVault(secure, root) }
}

// ── Storage-mode flows ──

internal fun MainActivity.currentMode(): StorageMode =
    runCatching { StorageMode.valueOf(prefs.getString(Prefs.STORAGE_MODE, null) ?: "") }
        .getOrDefault(StorageMode.APP)

internal fun MainActivity.chooseStorage(mode: StorageMode, folder: File? = null) {
    if (store.value != null || storageSwitching.value || refusedProductionFolder(folder)) return
    val choice = storageFolderChoice(mode, folder)
    if (choice.isCurrentAppStorage(currentMode(), missingFolder.value)) {
        requestMissingFolderRetry(choice.root, mayCreate = true)
        return
    }
    val handoff = StorageFolderHandoff(applicationContext, storageMigrationJournal, choice)
    val missingRoot = missingFolder.value
    val previousRoot = missingRoot ?: if (showRegrant.value) {
        storageFolderChoice(currentMode(), NotesStorage.chosenDeviceFolder(prefs)).root
    } else null
    val previousManager = SyncManager.currentProcessSyncManager()
    storageSwitching.value = true
    RunningStorageSwitch.job = lifecycleScope.launch {
        var committed = false
        try {
            startupVaultMutex.withLock {
                withContext(NonCancellable) {
                    when (val outcome = handoff.saveFolderChoice(previousManager, previousRoot)) {
                        StorageAdoptionOutcome.Restart -> {
                            committed = true
                            showOnboarding.value = false
                            showRegrant.value = false
                            missingFolder.value = null
                            vaultOpenFailed.value = false
                        }
                        StorageAdoptionOutcome.ConfirmDraftDiscard -> Unit
                        is StorageAdoptionOutcome.KeepCurrent -> showToast(
                            this@chooseStorage,
                            localization.localizedText(storageAdoptionFailureMessage(outcome.failure).path),
                            long = true,
                        )
                    }
                }
            }
        } finally {
            if (!committed) previousManager?.resumeAfterStorageMigrationFailure()
            storageSwitching.value = false
        }
        if (!committed) return@launch
        if (missingRoot != null || CrashReporter.requiresRestartForVault(choice.root)) restartApp()
        else openVault()
    }
}
