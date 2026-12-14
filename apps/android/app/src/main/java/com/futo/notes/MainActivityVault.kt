package com.futo.notes

import androidx.activity.compose.setContent
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.StorageMode
import com.futo.notes.sync.announceDeviceIdentity
import com.futo.notes.sync.hosted.HostedStoreBilling
import com.futo.notes.sync.hosted.HostedSyncBuild
import com.futo.notes.sync.hosted.hostedSetupForVault
import com.futo.notes.ui.showToast
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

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
    showOnboarding.value || showRegrant.value || storageRecoveryFailure.value != null

/**
 * Build the vault-dependent objects for [root] — mirrors what onCreate used
 * to do inline. Touches no disk on the main thread: `NotesStore` is lazy +
 * scans off-main, and search/crash scans run on IO. Makes `store` non-null,
 * which flips setContent from the picker to the shell.
 */
internal fun MainActivity.initVault(root: File) {
    notesRoot = root

    // Crash pipeline [app.md:61]: persist uncaught exceptions to
    // <vault>/.crashlogs on the way down (then chain to the platform handler);
    // the scan below offers them for upload.
    CrashReporter.install(root, BuildConfig.VERSION_NAME)

    val s = NotesStore(root, File(filesDir, "search"), NoteSortPreference.read(prefs))
    // One manager per process: a recreated activity re-attaches to the
    // session its predecessor opened instead of opening a second one.
    val manager = SyncManager.forVault(s.rootPath, secure, prefs)
    if (isSyncInitialized() && sync !== manager) sync.detachActivity(this)
    sync = manager
    // Sync writes bypass local mutations, so project the engine-reported
    // affected rows and deliver the same summary to an open editor.
    sync.attachStore(this) { summary -> s.localTreeChanged(summary) }
    // Auto-push local edits: every NotesStore mutation signals the live loop,
    // which debounces and pushes to peers (no-op when not connected).
    s.onLocalChange = { sync.noteChanged() }
    s.onSortOrderChanged = { order -> NoteSortPreference.write(prefs, order) }

    // Before the restore: the vault can open after onStart, or after onStop
    // (startup recovery is async), and the restore must know which.
    sync.bindActivity(this, lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED))
    // Silent sync-session restore [sync.md:91] — off-main, fire-and-forget,
    // never gates render. No-op when no password is stored, or when a
    // previous activity's session is still held. The device
    // identity goes first, off-main (its FFI call can load the library): the
    // server keys this phone's session row on it, and Devices & access names
    // the phone with it.
    lifecycleScope.launch {
        withContext(Dispatchers.IO) { runCatching { announceDeviceIdentity(contentResolver) } }
        sync.restoreSession(s.rootPath)
        reopenUnsavedRecoveryKey(s.rootPath)
    }

    // Crash-log scan [settings.md:43] — backgrounded, never gates render. Each
    // report is scrubbed through the store `s` already owns (no bootstrap
    // needed), taking its vault gate one report at a time.
    lifecycleScope.launch(Dispatchers.IO) {
        // Recorded process deaths become report files first, whatever the
        // setting, as an uncaught exception's report does.
        val exitsImported = ProcessExitReports.importNewExits(this@initVault, root, prefs)
        if (!prefs.getBoolean(Prefs.CRASH_ENABLED, true)) return@launch
        val loaded = CrashReporter.loadPendingReports(root) { reportJson ->
            s.withCore { s.core.scrubCrashReport(reportJson) }
        }
        val pending = ProcessExitReports.readyPendingReports(loaded, exitsImported)
        if (pending.isEmpty()) return@launch
        // Scrubbing took a while and Settings is usable meanwhile: decide on
        // what the user chose last, not on what they had at launch.
        if (!prefs.getBoolean(Prefs.CRASH_ENABLED, true)) return@launch
        if (prefs.getBoolean(Prefs.CRASH_ALWAYS_SEND, false)) {
            CrashReporter.sendPendingReports(pending, null)
        } else {
            withContext(Dispatchers.Main) { pendingCrashReports.value = pending }
        }
    }

    store.value = s
    restoreStorePurchases()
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

/** First-run picker confirm: DEVICE goes through the permission grant first. */
internal fun MainActivity.chooseStorage(mode: StorageMode) {
    if (mode == StorageMode.DEVICE) requestDeviceAccess { finalizeFreshChoice(StorageMode.DEVICE) }
    else finalizeFreshChoice(mode)
}

internal fun MainActivity.finalizeFreshChoice(mode: StorageMode) {
    prefs.edit().putString(Prefs.STORAGE_MODE, mode.name).apply()
    showOnboarding.value = false
    initVault(NotesStorage.rootFor(this, mode, NotesStorage.isDevBuild))
}
