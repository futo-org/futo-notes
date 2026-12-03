package com.futo.notes

import android.content.SharedPreferences
import kotlinx.coroutines.launch

/** The process's one manager and the vault it syncs. */
private var process: Pair<String, SyncManager>? = null

/**
 * The manager for [notesRoot], one per process. A recreated activity
 * (Back at the root, a fold, split-screen, a keyboard attached, "Don't
 * keep activities") gets the manager its predecessor used, so one
 * vault never has two Rust sessions with separate cycle gates: the
 * cycle a backgrounding stop is still finishing, a reset, a heal and a
 * new connect all wait on the same gate. A different root replaces the
 * manager, stopping the old one's live sync gracefully. Main thread
 * only. → live-sync.md
 */
internal fun SyncManager.Companion.forVault(
    notesRoot: String,
    secure: SecureStore?,
    prefs: SharedPreferences?,
): SyncManager {
    process?.let { (root, manager) ->
        if (root == notesRoot) return manager
        manager.client?.let { c -> manager.scope.launch { c.stopLiveAndWait() } }
    }
    return SyncManager(secure, prefs).also { process = notesRoot to it }
}

/** Forgets the process's manager. Tests only. */
internal fun SyncManager.Companion.forgetProcessManager() { process = null }
