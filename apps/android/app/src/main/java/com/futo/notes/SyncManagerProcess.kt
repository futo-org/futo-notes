package com.futo.notes

import android.content.SharedPreferences
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import uniffi.futo_notes_ffi.SyncClient
import uniffi.futo_notes_ffi.SyncSummary

/** The process's one manager and the vault it syncs. */
private var process: Pair<String, SyncManager>? = null

internal fun SyncManager.Companion.currentProcessSyncManager(): SyncManager? = process?.second

internal fun SyncManager.retireProcessSyncManager() {
    if (process?.second === this) process = null
}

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
        manager.client?.let { c -> manager.launchGracefulStop(c) }
    }
    return SyncManager(secure, prefs).also { process = notesRoot to it }
}

/** Forgets the process's manager. Tests only. */
internal fun SyncManager.Companion.forgetProcessManager() {
    process = null
    synchronized(drainingStops) { drainingStops.clear() }
}

/** Graceful stops still finishing, whichever manager or client began
 *  them. A client can be forgotten (a cancelled disconnect, a revoked
 *  hosted session) or a manager replaced (another root, then back) while
 *  its cycle still writes to the vault, so the wait cannot go through
 *  `client`. */
private val drainingStops = mutableListOf<Job>()

/** Stops [c]'s live sync gracefully without waiting; [awaitDrainingStops]
 *  waits for it. */
internal fun SyncManager.launchGracefulStop(c: SyncClient) {
    val job = scope.launch { c.stopLiveAndWait() }
    synchronized(drainingStops) {
        drainingStops.removeAll { it.isCompleted }
        drainingStops += job
    }
}

/** Returns once every graceful stop begun so far has finished: a reset,
 *  a new session or a storage move waits here before touching the vault. */
internal suspend fun awaitDrainingStops() {
    synchronized(drainingStops) { drainingStops.toList() }.forEach { it.join() }
}

/**
 * The activities borrowing the process's manager. Live sync runs while at
 * least one is started: in a recreation the old activity can stop after the
 * new one started, and that stop must not pause the new one's sync. Every
 * attached store receives each sync summary; one that lands while none is
 * attached is held for the next, because a cycle draining across a
 * recreation may write to disk after the new store read it. Main thread only.
 */
internal class ActivityBindings {
    val started = mutableSetOf<Any>()
    val stores = LinkedHashMap<Any, (SyncSummary) -> Unit>()
    val held = mutableListOf<SyncSummary>()
}

/** Invoked on the main thread after a sync that changed the vault on disk:
 *  the complete summary lets each [NotesStore] project only affected rows
 *  and lets an open editor render the engine's disposition. */
internal fun SyncManager.reportLocalTreeChanged(summary: SyncSummary) {
    val stores = bindings.stores.values.toList()
    if (stores.isEmpty()) bindings.held += summary else stores.forEach { it(summary) }
}

/** [activity]'s store now receives sync summaries, held ones first. */
fun SyncManager.attachStore(
    activity: Any,
    report: (SyncSummary) -> Unit,
) {
    bindings.stores[activity] = report
    val held = bindings.held.toList()
    bindings.held.clear()
    held.forEach(report)
}

/** [activity] has its vault open: counted if [started]. Called before the
 *  session restore, so a vault that opens after the app went to the
 *  background (startup recovery is async) does not go live there. */
fun SyncManager.bindActivity(activity: Any, started: Boolean) {
    if (started) activityStarted(activity) else if (bindings.started.isEmpty()) inForeground = false
}

fun SyncManager.activityStarted(activity: Any) {
    if (bindings.started.add(activity) && bindings.started.size == 1) resumeLiveAsync()
}

/** [activity] stopped, or was destroyed without stopping. */
fun SyncManager.activityStopped(activity: Any) {
    if (bindings.started.remove(activity) && bindings.started.isEmpty()) pauseLive()
}

/** [activity] is destroyed: no longer started, and its store gets no more summaries. */
fun SyncManager.detachActivity(activity: Any) {
    activityStopped(activity)
    bindings.stores.remove(activity)
}
