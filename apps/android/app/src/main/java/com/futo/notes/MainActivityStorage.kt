package com.futo.notes

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.lifecycle.lifecycleScope
import com.futo.notes.storage.activateStagedStorageMigration
import com.futo.notes.storage.copyKeepsSource
import com.futo.notes.storage.FolderOwner
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.PendingStorageMigration
import com.futo.notes.storage.RunningStorageSwitch
import com.futo.notes.storage.StorageActivationOutcome
import com.futo.notes.storage.storageAdoptionFailureMessage
import com.futo.notes.storage.StorageAdoptionOutcome
import com.futo.notes.storage.StorageDestination
import com.futo.notes.storage.StorageMigrationPhase
import com.futo.notes.storage.StorageMode
import com.futo.notes.storage.StorageStartupRecovery
import com.futo.notes.storage.storageSwitchFailureMessage
import com.futo.notes.storage.storageSwitchFailureStage
import com.futo.notes.storage.unverifiedDestinationReason
import com.futo.notes.storage.storageSwitchPlan
import com.futo.notes.storage.StorageSwitchPlan
import com.futo.notes.ui.showToast
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

internal fun MainActivity.applyStorageStartup(recovery: StorageStartupRecovery) {
    storageRecoveryFailure.value = recovery.failure
    if (recovery.failure != null) android.util.Log.e("FutoStorage", "Storage recovery failed")
    val startup = recovery.startup
    if (startup == null) {
        storageResolving.value = false
        return
    }
    if (startup.needsOnboarding) {
        showOnboarding.value = true
    } else {
        val mode = startup.mode!!
        // Pin the derived mode (grandfathered INTERNAL / pre-11 APP) so later
        // launches resolve deterministically without re-detecting.
        prefs.edit().putString(Prefs.STORAGE_MODE, mode.name).apply()
        if (mode == StorageMode.DEVICE && !NotesStorage.hasDeviceAccess()) {
            showRegrant.value = true
        } else {
            openVault()
            return
        }
    }
    storageResolving.value = false
}

internal fun MainActivity.openVault() {
    lifecycleScope.launch {
        startupVaultMutex.withLock {
            if (storageSwitching.value || store.value != null) return@withLock
            storageResolving.value = true
            var refusedSavedFolder = false
            var refusedRoot = false
            val choice = withContext(Dispatchers.IO) {
                val mode = currentMode()
                // A saved folder a dev build must not open (a production mark since it was
                // chosen, or chosen before marks, or the production default or a folder around
                // it) is not opened: this launch uses the default folder. The app-wide
                // self-hosted sync password belongs to the refused folder's server, so it is
                // forgotten, and the saved folder is cleared: the default folder must not
                // upload there, and later credentials must not attach to that folder;
                // reconnecting is the user's call (M3).
                val chosen = if (mode == StorageMode.DEVICE) {
                    NotesStorage.resolveSavedDeviceFolder(prefs, forgetPassword = { secure.clearPassword() })
                        .also { refusedSavedFolder = it.fellBack }
                        .chosen
                } else {
                    null
                }
                storageFolderChoice(mode, chosen).also { picked ->
                    // Every open is checked, the default folder too: a production mark at the
                    // default path refuses it, and nothing is written there first.
                    if (picked.mode == StorageMode.DEVICE && NotesStorage.folderOwnerRefusal(picked.root) != null) {
                        refusedRoot = true
                    }
                }
            }
            if (refusedSavedFolder) {
                showToast(
                    this@openVault,
                    localization.localizedText("storage.android.folderOtherBuild") + "\n" +
                        localization.localizedText("storage.android.folderOtherBuildSyncOff"),
                    long = true,
                )
            }
            val manager = SyncManager.forVault(choice.root.absolutePath, secure, prefs)
            val usable = !refusedRoot && !manager.notesFolderMissing && withContext(Dispatchers.IO) {
                choice.prepareFolder(noBackupFilesDir).let { opened ->
                    // The mark that keeps a dev build out of production's folder, written once the
                    // folder is open and never over another kind's mark or through a link.
                    if (opened && choice.mode == StorageMode.DEVICE && NotesStorage.claimFolder(choice.root) != null) {
                        refusedRoot = true
                        false
                    } else {
                        opened
                    }
                }
            }
            if (refusedRoot && !refusedSavedFolder) {
                showToast(this@openVault, localization.localizedText("storage.android.folderOtherBuild"), long = true)
            }
            if (storageSwitching.value) return@withLock
            if (usable && !manager.notesFolderMissing) {
                missingFolder.value = null
                vaultOpenFailed.value = false
                initVault(choice, manager)
            } else {
                manager.haltForMissingNotesFolder()
                missingFolder.value = choice.root
            }
            storageResolving.value = false
        }
    }
}

/** A dev build's switch to the production notes folder, refused out loud (M3). */
internal fun MainActivity.refusedProductionFolder(folder: File?): Boolean {
    if (folder == null || !NotesStorage.isProductionFolderForDevBuild(folder)) return false
    showToast(this, localization.localizedText("storage.folderPicker.refusal.productionNotes"), long = true)
    return true
}

internal fun MainActivity.storageFolderChoice(mode: StorageMode, chosenFolder: File?): StorageFolderChoice {
    val root = when (mode) {
        StorageMode.DEVICE -> chosenFolder ?: NotesStorage.defaultDeviceRoot(NotesStorage.isDevBuild)
        else -> NotesStorage.rootFor(this, mode, NotesStorage.isDevBuild)
    }
    return StorageFolderChoice(mode, chosenFolder, root)
}

/**
 * Settings change-location confirm. [folder] is Device storage's, null for the
 * default. Two Device folders are the same mode, so the roots are compared.
 */
internal fun MainActivity.performStorageChange(mode: StorageMode, folder: File? = null) {
    if (refusedProductionFolder(folder)) return
    val choice = storageFolderChoice(mode, folder)
    if (choice.root.absolutePath == notesRoot.absolutePath) return
    if (mode == StorageMode.DEVICE) requestDeviceAccess { planStorageChange(choice) }
    else planStorageChange(choice)
}

/**
 * Copying the vault and re-pointing at an existing one are different
 * operations, so what is already in the target decides which one runs. Moving
 * from one Device folder to another never copies: the new folder is opened
 * as it is, and the old one keeps its notes. Either way the user confirms
 * first ([confirmStorageSwitch]).
 */
private fun MainActivity.planStorageChange(choice: StorageFolderChoice) {
    if (storageSwitching.value) return
    val current = store.value ?: return
    val to = choice.root
    val from = currentMode()
    val copiesNotes = !(choice.mode == StorageMode.DEVICE && from == StorageMode.DEVICE)
    lifecycleScope.launch {
        // Before anything is inspected, copied or created there (M3).
        if (choice.mode == StorageMode.DEVICE &&
            withContext(Dispatchers.IO) { NotesStorage.folderOwnerRefusal(to) } != null
        ) {
            showToast(this@planStorageChange, localization.localizedText("storage.android.folderOtherBuild"), long = true)
            return@launch
        }
        val canResumeCopy = copiesNotes && withContext(Dispatchers.IO) {
            hasPreparedCopyFor(from, choice)
        }
        val destination = current.inspectVaultDestination(to, canResumeCopy)
        when (val plan = storageSwitchPlan(destination, copiesNotes)) {
            is StorageSwitchPlan.Migrate, is StorageSwitchPlan.OpenExisting ->
                pendingStorageSwitch.value = PendingStorageSwitch(
                    choice,
                    plan,
                    // A copy carries sync along; opening a folder ends it.
                    endsSync = plan is StorageSwitchPlan.OpenExisting && sync.hasSavedPassword(),
                    requiresExistingFolder = destination != StorageDestination.Empty ||
                        withContext(Dispatchers.IO) { to.exists() },
                )
            StorageSwitchPlan.Refuse, StorageSwitchPlan.RefuseNested -> {
                android.util.Log.e("FutoStorage", "Storage switch refused: $plan")
                val reason =
                    if (plan == StorageSwitchPlan.RefuseNested) "storage.android.folderNested"
                    else "storage.android.folderUnavailable"
                showToast(this@planStorageChange, localization.localizedText(reason), long = true)
            }
        }
    }
}

/** The confirmation's Continue: the copy, or opening the folder as it is. */
internal fun MainActivity.confirmStorageSwitch(pending: PendingStorageSwitch) {
    pendingStorageSwitch.value = null
    when (pending.plan) {
        is StorageSwitchPlan.Migrate -> performSwitch(pending.choice, pending.plan.installedCopy != null)
        is StorageSwitchPlan.OpenExisting ->
            adoptExistingStorage(pending.choice, pending.requiresExistingFolder)
        StorageSwitchPlan.Refuse, StorageSwitchPlan.RefuseNested -> Unit
    }
}

internal fun MainActivity.adoptExistingStorage(
    choice: StorageFolderChoice,
    requiresExistingFolder: Boolean = false,
    discardUnsavedEdit: Boolean = false,
): Unit {
    if (storageSwitching.value || pendingDraftDiscard.value != null || refusedProductionFolder(choice.chosenFolder)) {
        return
    }
    val current = store.value ?: return
    val app = applicationContext
    val manager = sync
    val strings = localization
    val switching = storageSwitching
    val handoff = StorageFolderHandoff(app, storageMigrationJournal, choice)
    storageSwitchMessage.value = "storage.android.openingNotes"
    switching.value = true
    RunningStorageSwitch.job = manager.scope.launch {
        var committed = false
        try {
            current.beginStorageMigrationWhenIdle()
            val outcome = handoff.saveFolderChoice(
                manager = manager,
                previousRoot = File(current.rootPath),
                requiresExistingFolder = requiresExistingFolder,
                flushDrafts = { current.flushDraftsForVaultHandoff() },
                discardUnsavedEdit = discardUnsavedEdit,
            )
            when (outcome) {
                StorageAdoptionOutcome.Restart -> {
                    committed = true
                    restartApp(app)
                }
                StorageAdoptionOutcome.ConfirmDraftDiscard -> {
                    pendingDraftDiscard.value = {
                        adoptExistingStorage(choice, requiresExistingFolder, discardUnsavedEdit = true)
                    }
                }
                is StorageAdoptionOutcome.KeepCurrent -> {
                    android.util.Log.e("FutoStorage", "Storage adoption failed: ${outcome.failure}")
                    showToast(
                        app,
                        strings.localizedText(storageAdoptionFailureMessage(outcome.failure).path),
                        long = true,
                    )
                }
            }
        } finally {
            if (!committed) {
                current.resumeAfterStorageMigrationFailure()
                manager.resumeAfterStorageMigrationFailure()
                switching.value = false
            }
        }
    }
}

private fun MainActivity.hasPreparedCopyFor(from: StorageMode, choice: StorageFolderChoice): Boolean {
    if (choice.mode == StorageMode.DEVICE && NotesStorage.chosenDeviceFolder(prefs) != choice.chosenFolder) {
        return false
    }
    return storageMigrationJournal.hasPreparedCopy(from, choice.mode)
}

private fun MainActivity.performSwitch(choice: StorageFolderChoice, resumeInstalledCopy: Boolean) {
    if (storageSwitching.value) return
    val current = store.value ?: return
    val previousMode = currentMode()
    val newMode = choice.mode
    val to = choice.root
    val mayCreate = choice.mayCreate
    storageSwitchMessage.value = "storage.android.copyingNotes"
    storageSwitching.value = true
    // Latch sync synchronously. onStop may fire as soon as the picker Activity
    // loses focus; it must not abort the graceful sync stop.
    sync.beginStorageMigration()
    current.suppressAutoPush = true
    // In the process-wide sync manager's scope, not this activity's, so a
    // recreation mid-switch (a fold) cannot cancel it part-way; hence locals
    // rather than this activity's fields.
    val app = applicationContext
    val manager = sync
    val journal = storageMigrationJournal
    val appPrefs = prefs
    val secrets = secure
    val switching = storageSwitching
    val strings = localization
    RunningStorageSwitch.job = manager.scope.launch {
        // A save in progress finishes first, behind the switching overlay.
        current.beginStorageMigrationWhenIdle()
        val prepared = PendingStorageMigration(
            from = previousMode,
            to = newMode,
            phase = StorageMigrationPhase.PREPARED,
            cleanupRequired = false,
        )
        var destinationUnverified: FolderOwner.Unverified? = null
        val outcome = runCatching {
            manager.quiesceForStorageMigration()
            withContext(Dispatchers.IO) {
                if (resumeInstalledCopy) {
                    check(hasPreparedCopyFor(previousMode, choice)) { "Storage copy is no longer in progress" }
                }
                if (newMode == StorageMode.DEVICE && NotesStorage.chosenDeviceFolder(appPrefs) != choice.chosenFolder) {
                    // Retire the old record before changing the path it resolves to.
                    journal.clear().getOrThrow()
                    val saved = appPrefs.edit()
                        .apply { NotesStorage.putDeviceFolder(this, choice.chosenFolder) }
                        .commit()
                    check(saved) { "Storage copy destination preference could not be saved" }
                }
                secrets.clearAllHostedFor(to.absolutePath)
                journal.write(prepared).getOrThrow()
            }
            val migrated = current.migrateVault(choice, resumeInstalledCopy, app.noBackupFilesDir)
            // The verified copy carries this build's mark before the source can go (finalize
            // below), and must pass the exact check every launch runs on it (its folder cap
            // included): a destination this build would refuse at the next start is not
            // switched to, or the source removed with it. A mark that cannot be written fails
            // the move too (M3).
            val unverified = if (newMode == StorageMode.DEVICE && migrated !is NotesStorage.MigrationOutcome.Failed) {
                withContext(Dispatchers.IO) { NotesStorage.claimAndVerifyMigratedFolder(to) }
            } else {
                null
            }
            if (unverified != null) {
                destinationUnverified = unverified
                NotesStorage.MigrationOutcome.Failed(
                    "The copy could not be verified as openable. The original notes are unchanged.",
                )
            } else {
                migrated
            }
        }.getOrElse {
            NotesStorage.MigrationOutcome.Failed(
                "The notes folder could not be moved. The original notes are unchanged.",
            )
        }
        val decision = NotesStorage.storageSwitchDecision(outcome)
        val failureStage = storageSwitchFailureStage(decision)
        val activation = activateStagedStorageMigration(
            prepared = prepared,
            decision = decision,
            writeJournal = { record ->
                withContext(Dispatchers.IO) {
                    journal.write(record).isSuccess
                }
            },
            finalizeSource = {
                runCatching {
                    current.finalizeVaultMigration(
                        to,
                        allowSourceRemoval = !copyKeepsSource(previousMode),
                        mayCreate = mayCreate,
                    )
                }.getOrNull()
            },
            commitPreference = { mode ->
                withContext(Dispatchers.IO) {
                    appPrefs.edit().putString(Prefs.STORAGE_MODE, mode.name).commit()
                }
            },
            clearJournal = {
                withContext(Dispatchers.IO) { journal.clear() }
            },
        )
        if (activation == StorageActivationOutcome.Restart) {
            restartApp(app)
            return@launch
        }

        withContext(Dispatchers.IO) {
            appPrefs.edit()
                .putString(Prefs.STORAGE_MODE, previousMode.name)
                .commit()
        }
        current.suppressAutoPush = false
        current.resumeAfterStorageMigrationFailure()
        switching.value = false
        manager.resumeAfterStorageMigrationFailure()
        showToast(
            app,
            storageSwitchFailureMessage(failureStage).let {
                strings.localizedText(it.path, it.arguments)
            } + (destinationUnverified?.let { "\n" + strings.localizedText(unverifiedDestinationReason(it)) } ?: ""),
            long = true,
        )
        if (activation is StorageActivationOutcome.KeepSource) {
            android.util.Log.e(
                "FutoStorage",
                "Storage switch failed at $failureStage: ${activation.failure}",
            )
        }
    }
}

/**
 * Request the "All files access" special permission (Android 11+). The
 * settings screen returns no result code, so [allFilesLauncher]'s callback
 * re-checks [NotesStorage.hasDeviceAccess] and runs [onGranted].
 */
internal fun MainActivity.requestDeviceAccess(onGranted: () -> Unit) {
    if (!NotesStorage.deviceModeSupported()) {
        showToast(
            this,
            localization.localizedText("storage.android.permission.unsupported"),
            long = true,
        )
        return
    }
    if (NotesStorage.hasDeviceAccess()) { onGranted(); return }
    pendingDeviceAction = onGranted
    val perApp = Intent(
        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
        Uri.fromParts("package", packageName, null),
    )
    runCatching { allFilesLauncher.launch(perApp) }.onFailure {
        // Some OEMs lack the per-app deep link — fall back to the global list.
        runCatching { allFilesLauncher.launch(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
    }
}

internal fun MainActivity.restartApp() = restartApp(this)

/** Relaunches the app in a new process; startup recovery then reads the
 *  migration journal. Takes any context, so it works after the activity
 *  that ran the migration was destroyed. */
internal fun restartApp(context: android.content.Context) {
    context.packageManager.getLaunchIntentForPackage(context.packageName)?.let {
        it.addFlags(Intent.FLAG_ACTIVITY_CLEAR_TASK or Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(it)
    }
    Runtime.getRuntime().exit(0)
}
