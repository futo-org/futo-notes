package com.futo.notes.storage

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.os.Environment
import com.futo.notes.BuildConfig
import com.futo.notes.Prefs
import java.io.File

/** Where the note vault lives on disk. Mirrors Obsidian's two storage modes. */
enum class StorageMode { DEVICE, APP, INTERNAL }

enum class StorageRootState { PRESENT, ABSENT, UNAVAILABLE }

/**
 * The single source of truth for the vault location + how to move it.
 *
 *  - DEVICE   — a folder in shared storage the user can open from the Files
 *               app, back up, and sync with other apps: the one they chose
 *               ([Prefs.DEVICE_FOLDER]), else `Documents/FUTO Notes`.
 *               Needs the "All files access" (`MANAGE_EXTERNAL_STORAGE`) special
 *               permission (Android 11+).
 *  - APP      — the app-specific external dir
 *               (`Android/data/<pkg>/files/futo-notes`): no permission, but
 *               invisible to the stock Files app on Android 11+ and deleted on
 *               uninstall.
 *  - INTERNAL — legacy app-private internal storage (`filesDir/futo-notes`), the
 *               pre-feature location. Existing installs are grandfathered here so
 *               an update never moves their notes silently; they opt in via
 *               Settings.
 *
 * The path-decision + migration logic are PURE (operate on [File]/booleans) so
 * they unit-test without the Android framework — mirroring
 * [SyncManager.defaultServer]'s testable selector. The [Context]/[Environment]
 * glue is the thin layer below.
 */
object NotesStorage {
    private const val VAULT_DIR = "futo-notes"

    /** Dev install = the `.dev` applicationId (also `.perf.dev`). Data isolation
     *  follows that split, never BuildConfig.DEBUG: the perf build is
     *  non-debuggable, so DEBUG is false there. */
    fun isDevApplicationId(applicationId: String): Boolean = applicationId.endsWith(".dev")

    val isDevBuild: Boolean get() = isDevApplicationId(BuildConfig.APPLICATION_ID)

    /** dev/prod guard for DEVICE mode: the public Documents folder is NOT
     *  package-scoped, so a dev build must use a distinct folder name or a dev
     *  install would write into the production vault. (APP/INTERNAL already
     *  isolate via the `.dev` applicationId on their package-scoped paths.) */
    fun deviceFolderName(isDevBuild: Boolean): String =
        if (isDevBuild) "FUTO Notes Dev" else "FUTO Notes"

    /** DEVICE mode relies on All-files access, an Android 11+ (API 30) mechanism.
     *  On older devices only APP storage is offered. */
    fun deviceModeSupported(): Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

    data class Startup(val mode: StorageMode?, val needsOnboarding: Boolean)

    data class StorageRecoveryDecision(
        val activeMode: StorageMode,
        val repairPreferenceTo: StorageMode?,
    )

    fun storageRecoveryDecision(
        savedMode: String?,
        pending: PendingStorageMigration,
        sourceState: StorageRootState = StorageRootState.PRESENT,
    ): StorageRecoveryDecision {
        val activeMode = when (pending.phase) {
            StorageMigrationPhase.PREPARED -> pending.from
            StorageMigrationPhase.FINALIZING -> {
                when {
                    pending.isSourceRemovalForbidden &&
                        sourceState == StorageRootState.PRESENT ->
                        pending.from
                    sourceState != StorageRootState.UNAVAILABLE -> pending.to
                    else -> error(
                        "An interrupted finalization without a confirmed source removal requires intervention"
                    )
                }
            }
            StorageMigrationPhase.ACTIVATED -> pending.to
        }
        val saved = savedMode?.let { runCatching { StorageMode.valueOf(it) }.getOrNull() }
        return StorageRecoveryDecision(
            activeMode = activeMode,
            repairPreferenceTo = activeMode.takeIf { it != saved },
        )
    }

    /**
     * Decide the vault location at launch (PURE).
     *  - a saved mode wins (returning user).
     *  - else a non-empty internal vault = an existing install → grandfather on
     *    INTERNAL (never repoint silently).
     *  - else a fresh install → show the picker when DEVICE is available,
     *    otherwise default straight to APP (pre-Android-11).
     */
    fun decideStartup(
        savedMode: String?,
        internalVaultExists: Boolean,
        deviceModeSupported: Boolean,
    ): Startup {
        savedMode?.let { raw ->
            runCatching { StorageMode.valueOf(raw) }.getOrNull()?.let { return Startup(it, false) }
        }
        if (internalVaultExists) return Startup(StorageMode.INTERNAL, false)
        return if (deviceModeSupported) Startup(null, true) else Startup(StorageMode.APP, false)
    }

    /** Whether [dir] looks like an existing vault (a directory with any content). */
    fun looksLikeExistingVault(dir: File): Boolean =
        dir.isDirectory && (dir.listFiles()?.isNotEmpty() == true)

    // ── Android glue (exercised on-device, not in JVM unit tests) ──

    fun internalRoot(context: Context): File = File(context.filesDir, VAULT_DIR)

    fun appRoot(context: Context): File =
        File(context.getExternalFilesDir(null) ?: context.filesDir, VAULT_DIR)

    @Suppress("DEPRECATION")
    fun defaultDeviceRoot(isDevBuild: Boolean): File =
        File(
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS),
            deviceFolderName(isDevBuild),
        )

    /** The folder the user chose for Device storage, or null for the default. A dev
     *  build never reads back a production folder, however it was saved (M3). */
    fun chosenDeviceFolder(prefs: SharedPreferences): File? =
        prefs.getString(Prefs.DEVICE_FOLDER, null)?.let(::File)?.takeUnless(::isProductionFolderForDevBuild)

    /**
     * A dev build next to, inside, or above the production notes folder (M3).
     * The picker refuses these with a reason; every switch also checks here, so
     * no other entry point (a test hook, a stale preference) can reach one.
     */
    fun isProductionFolderForDevBuild(folder: File): Boolean =
        isDevBuild && touchesFolder(folder, defaultDeviceRoot(isDevBuild = false))

    /**
     * Whether a dev build must not open [folder] (see [FolderOwner]); a production
     * build is never refused. The dev build's own default folder never carried a
     * mark, so it alone is exempt from the unmarked-but-synced rule. Disk reads:
     * never on the main thread.
     */
    fun folderOwnerRefusal(folder: File): FolderOwnerRefusal? =
        FolderOwner.refusal(
            BuildConfig.APPLICATION_ID,
            folder,
            isOwnDefault = canonicalSpelling(folder) == canonicalSpelling(defaultDeviceRoot(isDevBuild)),
        )

    /**
     * Marks Device storage's open [folder] as this build's, never over a mark naming the
     * other kind of build or through a link. Null when the build may go on, else why not
     * (a dev build only). Disk writes: never on the main thread.
     */
    fun claimFolder(folder: File): FolderOwnerRefusal? = FolderOwner.claim(BuildConfig.APPLICATION_ID, folder)

    /**
     * For a Device folder a copy just filled, before the source is removed: claims its mark
     * (a failed write fails it) and runs the exact ownership check every launch runs on the
     * populated folder. Null when this build can reopen it. Disk reads and writes: never on
     * the main thread.
     */
    fun claimAndVerifyMigratedFolder(folder: File): FolderOwner.Unverified? =
        FolderOwner.claimAndVerify(
            BuildConfig.APPLICATION_ID,
            folder,
            isOwnDefault = canonicalSpelling(folder) == canonicalSpelling(defaultDeviceRoot(isDevBuild)),
        )

    /** What a launch does about the Device folder saved in preferences. */
    data class SavedDeviceFolder(
        /** The folder to open, null for the default. */
        val chosen: File?,
        /** A saved folder was not opened: the launch fell back to the default. */
        val fellBack: Boolean,
    )

    /**
     * The saved Device folder a launch may open. A saved folder this build must not open
     * (a production or unverifiable mark, or [chosenDeviceFolder] rejecting it: the production
     * default, or a path around or inside it) is not opened: the launch falls back to the
     * default folder, and the fallback is made permanent here. The app-wide self-hosted
     * password belongs to the refused folder's server, so [forgetPassword] runs (the default
     * folder must not reconnect old credentials), and the saved folder is cleared from
     * preferences (new credentials entered for the default folder must not attach to the old
     * folder if it becomes acceptable again). Disk reads: never on the main thread.
     */
    fun resolveSavedDeviceFolder(
        prefs: SharedPreferences,
        forgetPassword: () -> Unit,
        savedFolder: (SharedPreferences) -> File? = ::chosenDeviceFolder,
        refusalOf: (File) -> FolderOwnerRefusal? = ::folderOwnerRefusal,
    ): SavedDeviceFolder {
        if (prefs.getString(Prefs.DEVICE_FOLDER, null) == null) return SavedDeviceFolder(null, false)
        val chosen = savedFolder(prefs)
        if (chosen != null && refusalOf(chosen) == null) return SavedDeviceFolder(chosen, false)
        runCatching { forgetPassword() }
        prefs.edit().remove(Prefs.DEVICE_FOLDER).commit()
        return SavedDeviceFolder(null, true)
    }

    /** Device storage's folder: the chosen one, else the default. */
    fun deviceRoot(prefs: SharedPreferences, isDevBuild: Boolean): File =
        chosenDeviceFolder(prefs) ?: defaultDeviceRoot(isDevBuild)

    fun putDeviceFolder(editor: SharedPreferences.Editor, chosenFolder: File?) {
        if (chosenFolder == null) editor.remove(Prefs.DEVICE_FOLDER)
        else editor.putString(Prefs.DEVICE_FOLDER, chosenFolder.absolutePath)
    }

    fun commitStorageFolderChoice(
        prefs: SharedPreferences, mode: StorageMode, chosenFolder: File?,
    ): Boolean {
        val previous = listOf(
            Prefs.STORAGE_MODE, Prefs.DEVICE_FOLDER, Prefs.SYNC_PASSWORD_IV, Prefs.SYNC_PASSWORD_CT,
        ).associateWith { prefs.getString(it, null) }
        val saved = prefs.edit()
            .putString(Prefs.STORAGE_MODE, mode.name)
            .apply { if (mode == StorageMode.DEVICE) putDeviceFolder(this, chosenFolder) }
            .remove(Prefs.SYNC_PASSWORD_IV)
            .remove(Prefs.SYNC_PASSWORD_CT)
            .commit()
        if (saved) return true

        // SharedPreferences.commit() updates the cache even when the disk write returns false.
        prefs.edit().apply { previous.forEach { (key, value) -> putString(key, value) } }.commit()
        return false
    }

    fun rootFor(context: Context, mode: StorageMode, isDevBuild: Boolean): File = when (mode) {
        StorageMode.INTERNAL -> internalRoot(context)
        StorageMode.APP -> appRoot(context)
        StorageMode.DEVICE -> deviceRoot(preferences(context), isDevBuild)
    }

    private fun preferences(context: Context): SharedPreferences =
        context.getSharedPreferences(Prefs.FILE, Context.MODE_PRIVATE)

    fun sourceStateForRecovery(
        context: Context,
        mode: StorageMode,
        isDevBuild: Boolean,
    ): StorageRootState {
        val root = when (mode) {
            StorageMode.INTERNAL -> internalRoot(context)
            StorageMode.APP -> {
                val external = context.getExternalFilesDir(null)
                    ?: return StorageRootState.UNAVAILABLE
                File(external, VAULT_DIR)
            }
            StorageMode.DEVICE -> {
                if (!deviceModeSupported() || !hasDeviceAccess()) {
                    return StorageRootState.UNAVAILABLE
                }
                val mediaState = Environment.getExternalStorageState()
                if (
                    mediaState != Environment.MEDIA_MOUNTED &&
                    mediaState != Environment.MEDIA_MOUNTED_READ_ONLY
                ) {
                    return StorageRootState.UNAVAILABLE
                }
                deviceRoot(preferences(context), isDevBuild)
            }
        }
        if (root.exists()) return StorageRootState.PRESENT
        val parent = root.parentFile
        return if (parent?.isDirectory == true && parent.canRead()) {
            StorageRootState.ABSENT
        } else {
            StorageRootState.UNAVAILABLE
        }
    }

    /** True when DEVICE mode is writable RIGHT NOW (permission actually held). */
    fun hasDeviceAccess(): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && Environment.isExternalStorageManager()

    /**
     * Picker default for first-run and Settings. INTERNAL is a legacy/grandfathered
     * storage mode, not a user-facing option; when Device storage is unavailable
     * (API < 30), App storage is the only valid picker target.
     */
    fun pickerInitialMode(initialMode: StorageMode, deviceModeSupported: Boolean): StorageMode =
        when {
            !deviceModeSupported -> StorageMode.APP
            initialMode == StorageMode.INTERNAL -> StorageMode.DEVICE
            else -> initialMode
        }

    // ── Migration (PURE) ──

    sealed interface MigrationOutcome {
        val migrated: Boolean get() = this is Migrated
        val files: Int get() = if (this is Migrated) this.files else 0

        data class Migrated(override val files: Int) : MigrationOutcome

        data object EmptySource : MigrationOutcome
        data object AlreadyAtDestination : MigrationOutcome
        data class Failed(val message: String) : MigrationOutcome
    }

    data class StorageSwitchDecision(
        val commitPreference: Boolean,
        val restart: Boolean,
        val requiresFinalization: Boolean,
        val feedback: String?,
    )

    /** The preference/restart boundary consumes only an explicit safe outcome. */
    fun storageSwitchDecision(outcome: MigrationOutcome): StorageSwitchDecision =
        when (outcome) {
            is MigrationOutcome.Failed ->
                StorageSwitchDecision(false, false, false, outcome.message)
            is MigrationOutcome.Migrated ->
                StorageSwitchDecision(true, true, true, null)
            MigrationOutcome.EmptySource,
            MigrationOutcome.AlreadyAtDestination,
            -> StorageSwitchDecision(true, true, false, null)
        }

}
