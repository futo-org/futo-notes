package com.futo.notes

import android.content.Intent
import android.provider.Settings
import com.futo.notes.storage.StorageMode
import java.io.File
import com.futo.notes.testhook.TestHooks

// ── Automation hooks (debug builds only) ──

/**
 * What a harness or an interactive session can ask this activity to do, by
 * name. Hooks call the same entry points the UI calls, so what they replace is
 * the tapping, not the code under test; `TestHooks` compiles to nothing in a
 * release build. Field names in `state` are read by
 * `tests/lib/android/testHooks.mjs`.
 */
internal fun MainActivity.testHooks(): Map<String, (Intent) -> Map<String, Any?>?> = mapOf(
    // Every field here replaces an accessibility-tree read, which costs ~2s and
    // reports whatever Compose last managed to render rather than app state
    // (docs/rules.md M21).
    "state" to {
        mapOf(
            "storageMode" to currentMode().name,
            "vaultPath" to if (isNotesRootInitialized()) notesRoot.path else null,
            "notes" to (store.value?.notes?.size ?: 0),
            // First-run only. The Settings change-location picker is an
            // ordinary screen now, so it is observed by its own label.
            "onboarding" to showOnboarding.value,
            "movingNotes" to storageSwitching.value,
            "awaitingStorageConfirmation" to (pendingStorageSwitch.value != null),
            // The folder the missing-folder screen names: found gone at launch,
            // or by a store call while the app runs. Else null.
            "missingFolder" to (
                missingFolder.value?.path ?: store.value?.takeIf { it.rootMissing }?.rootPath
            ),
            "shellVisible" to (store.value != null && !storageSwitching.value),
            // Whether the app-wide self-hosted password is stored: read off the
            // prefs keys, since decrypting it is Keystore work for off-main.
            "syncPasswordSaved" to prefs.contains(Prefs.SYNC_PASSWORD_CT),
            // The License row's state, read from the app rather than from
            // an accessibility dump (M21): "LOADING" until the stored pair
            // has been read off IO, then Rust's verdict.
            "license" to (license.view?.status?.name ?: "LOADING"),
        )
    },
    "storage-mode" to { intent ->
        val requested = intent.getStringExtra("mode").orEmpty()
        // Throwing is the contract for a bad argument: the ack carries the
        // reason, where a silent no-op would look like a hung switch.
        performStorageChange(
            runCatching { StorageMode.valueOf(requested) }.getOrElse {
                error("no such storage mode: $requested")
            },
            // Device storage's folder, as the picker would hand it over; absent = the default.
            intent.getStringExtra("folder")?.let(::File),
        )
        null
    },
    // A self-hosted password as a connect saves it, so a story can check what
    // opening another folder does with it without a server.
    "seed-sync-password" to {
        secure.storePassword("storage-story-password")
        // storePassword uses apply(); a commit() waits for outstanding applies,
        // so a force-stop right after the ack cannot lose the seed.
        check(prefs.edit().commit()) { "the seeded password was not written" }
        null
    },
    "confirm-storage" to {
        confirmStorageSwitch(
            checkNotNull(pendingStorageSwitch.value) { "no storage switch is awaiting confirmation" },
        )
        null
    },
)
