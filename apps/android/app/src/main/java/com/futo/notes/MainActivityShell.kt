package com.futo.notes

import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.lifecycleScope
import com.futo.notes.puppet.PuppetServerStart
import com.futo.notes.puppet.PuppetScreen
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.StorageMode
import com.futo.notes.storage.StorageSwitchPlan
import com.futo.notes.storage.copyKeepsSource
import com.futo.notes.storage.shownLastChanged
import com.futo.notes.storage.storageCopyNotice
import com.futo.notes.ui.CrashReportDialog
import com.futo.notes.ui.FeedbackScreen
import com.futo.notes.ui.navigation.AppNavigation
import com.futo.notes.ui.navigation.LicenseLandingEffect
import com.futo.notes.ui.navigation.Screen
import com.futo.notes.ui.NoteListScreen
import com.futo.notes.ui.SearchScreen
import com.futo.notes.ui.SettingsScreen
import com.futo.notes.ui.StorageOnboarding
import com.futo.notes.ui.StorageSwitchDialog
import com.futo.notes.ui.SyncScreen
import com.futo.notes.ui.pairing.AgentAccessScreen
import com.futo.notes.ui.pairing.DevicesAccessScreen
import com.futo.notes.ui.pairing.PairScreen
import com.futo.notes.ui.ThemeMode
import com.futo.notes.ui.switchFolder
import com.futo.notes.ui.components.ConfirmDialog
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/** The normal app once the vault location is known. */
@Composable
internal fun MainActivity.AppShell(
    s: NotesStore,
    themeMode: ThemeMode,
    onThemeMode: (ThemeMode) -> Unit,
    dark: Boolean,
) {
    AppNavigation(
        hasBootstrapped = s.hasBootstrapped,
        availableFolderPaths = s.folders,
        effects = { navigator ->
            val capture = imagePicker.pendingCamera
            LaunchedEffect(capture?.id, s.hasBootstrapped) {
                if (capture?.recovered == true && s.hasBootstrapped) {
                    if (capture.vaultRoot == s.rootPath && s.notes.any { it.id == capture.noteId }) {
                        navigator.openNote(capture.noteId)
                    } else imagePicker.finishCamera(capture.id)
                }
            }
            LicenseLandingEffect(license, navigator, modalUp = pendingCrashReports.value.isNotEmpty())
            // A hosted sign-in redirect lands on the Sync screen, whose wizard
            // finishes it — including one that started this process because
            // the phone killed the app while the browser was in front.
            val signInRedirect = com.futo.notes.sync.hosted.HostedSignInRedirects.pending
            LaunchedEffect(signInRedirect) {
                if (signInRedirect != null && navigator.currentScreen != Screen.Sync) navigator.openSync()
            }
            // An unconfirmed recovery key reopens its save screen at launch.
            val unsavedKey = unsavedRecoveryKey.value
            LaunchedEffect(unsavedKey) {
                if (!unsavedKey) return@LaunchedEffect
                if (navigator.currentScreen != Screen.Sync) navigator.openSync()
                unsavedRecoveryKey.value = false
            }
            // Debug builds only — compiles to nothing in release (puppet/PuppetServer.kt).
            PuppetServerStart(navigator, s, sync, prefs)
        },
    ) { screen, navigator, noteListState ->
        // Tags the entry, so a screen's verbs retire with it and not with the
        // transition that keeps it composed a moment longer.
        PuppetScreen(screen) { when (screen) {
            is Screen.Folder -> NoteListScreen(
                store = s,
                state = noteListState,
                folder = screen.path,
                onOpenNote = navigator::openNote,
                onCreate = navigator::openCreatedNote,
                onOpenFolder = navigator::openFolder,
                onFolderMoved = navigator::followFolderMove,
                onOpenSearch = navigator::openSearch,
                onOpenSettings = navigator::openSettings,
                onBack = navigator::goBack,
            )
            is Screen.Editor -> com.futo.notes.textfirst.TextFirstEditorScreen(
                store = s,
                initialNoteId = screen.noteId,
                autoFocus = screen.autoFocus,
                darkTheme = dark,
                onBack = navigator::goBack,
                onOpenNote = navigator::openNote,
                onOpenCreatedNote = navigator::openCreatedNote,
                imagePicker = imagePicker,
                registerLeave = { handler -> navigator.registerEditorLeave(screen, handler) },
            )
            is Screen.Search -> SearchScreen(
                store = s,
                query = navigator.searchQuery,
                onQueryChange = { navigator.searchQuery = it },
                onOpenNote = navigator::openNote,
                onBack = navigator::goBack,
            )
            is Screen.Settings -> SettingsScreen(
                store = s,
                sync = sync,
                license = license,
                themeMode = themeMode,
                onThemeMode = onThemeMode,
                selectedLanguageTag = appLanguage.selectedLanguageTag,
                onSelectLanguage = { languageTag -> selectLanguage(s, languageTag) },
                onOpenSync = navigator::openSync,
                onOpenFeedback = navigator::openFeedback,
                storageMode = currentMode(),
                onChangeStorage = navigator::openStorageLocation,
                onBack = navigator::goBack,
            )
            // Settings -> Storage location. A screen, not an overlay: Back and
            // Cancel are the same pop, and the Settings entry stays underneath
            // it (github#28). Confirming migrates + restarts; a confirm dialog
            // cancelled on the way leaves the user here, choice intact.
            is Screen.StorageLocation -> StorageOnboarding(
                currentMode = currentMode(),
                currentDeviceFolder = notesRoot.takeIf { currentMode() == StorageMode.DEVICE },
                deviceModeSupported = NotesStorage.deviceModeSupported(),
                onRequestDeviceAccess = { requestDeviceAccess(it) },
                onChooseApp = { performStorageChange(StorageMode.APP) },
                onChooseFolder = { folder -> performStorageChange(StorageMode.DEVICE, folder) },
                onCancel = navigator::goBack,
            )
            is Screen.Sync -> SyncScreen(
                store = s,
                sync = sync,
                secure = secure,
                onOpenPair = {
                    // A fresh choice every time; an invite already made stays
                    // alive and is listed under Unused invites.
                    sync.pairing.startPairing()
                    navigator.openSyncPair()
                },
                onOpenAccess = navigator::openSyncAccess,
                onBack = navigator::goBack,
            )
            is Screen.SyncPair -> PairScreen(
                pairing = sync.pairing,
                onBack = navigator::goBack,
            )
            is Screen.SyncAccess -> DevicesAccessScreen(
                pairing = sync.pairing,
                onOpenAgent = navigator::openSyncAgent,
                onBack = navigator::goBack,
            )
            is Screen.SyncAgent -> AgentAccessScreen(
                pairing = sync.pairing,
                sessionId = screen.sessionId,
                onSignedOut = navigator::popToSync,
                onBack = navigator::goBack,
            )
            is Screen.Feedback -> FeedbackScreen(
                picker = imagePicker,
                onBack = navigator::goBack,
                onSent = navigator::goBack,
            )
        } }
    }

    // Crash Report dialog [app.md:61]: shown when the startup scan found
    // reports and always-send is off. It shows the scrubbed reports and Send
    // posts exactly those. "Don't Send" is the desktop-parity permanent opt-out
    // and, like iOS, discards only the reports it showed.
    pendingCrashReports.value.takeIf { it.isNotEmpty() }?.let { reports ->
        CrashReportDialog(
            reportJson = reports.joinToString("\n\n") { it.report.toString() },
            onSend = { userNote, alwaysSend ->
                pendingCrashReports.value = emptyList()
                if (alwaysSend) prefs.edit().putBoolean(Prefs.CRASH_ALWAYS_SEND, true).apply()
                lifecycleScope.launch(Dispatchers.IO) {
                    CrashReportQueue.sendPendingReports(reports, userNote)
                }
            },
            onDontSend = {
                pendingCrashReports.value = emptyList()
                prefs.edit().putBoolean(Prefs.CRASH_ENABLED, false).apply()
                lifecycleScope.launch(Dispatchers.IO) {
                    CrashReportQueue.discard(reports)
                }
            },
        )
    }

    if (pendingDraftDiscard.value != null) {
        ConfirmDialog(
            title = localization.localizedText("notes.save.discardQuestion"),
            body = localization.localizedText("storage.android.discardUnsavedEdit"),
            confirmLabelKey = "notes.save.discard",
            onConfirm = {
                val discard = pendingDraftDiscard.value
                pendingDraftDiscard.value = null
                discard?.invoke()
            },
            onDismiss = { pendingDraftDiscard.value = null },
        )
    }

    pendingStorageSwitch.value?.let { pending ->
        val existing = pending.plan as? StorageSwitchPlan.OpenExisting
        val resumedCopy = (pending.plan as? StorageSwitchPlan.Migrate)?.installedCopy
        val from = switchFolder(
            currentMode(),
            notesRoot,
            notes = store.value?.notes?.size ?: 0,
            folders = store.value?.folders?.size ?: 0,
        )
        val to = switchFolder(
            pending.choice.mode,
            pending.choice.root,
            notes = existing?.notes ?: resumedCopy?.notes ?: 0,
            folders = existing?.folders ?: resumedCopy?.folders ?: 0,
            isEmpty = existing?.isEmpty ?: (resumedCopy == null),
            lastChangedMs = existing?.let { shownLastChanged(it, System.currentTimeMillis()) },
        )
        StorageSwitchDialog(
            from = from,
            to = to,
            endsSync = pending.endsSync,
            copyNotice = if (existing == null) storageCopyNotice(currentMode(), from.name, to.name) else null,
            removesSource = existing == null && !copyKeepsSource(currentMode()),
            onConfirm = { confirmStorageSwitch(pending) },
            onDismiss = { pendingStorageSwitch.value = null },
        )
    }
}
