package com.futo.notes

import com.futo.notes.localization.LocalizedMessage
import com.futo.notes.SyncManager.Companion.restoreBranch
import com.futo.notes.SyncManager.RestoreBranch
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.futo_notes_ffi.SyncClient
import uniffi.futo_notes_ffi.SyncException

/** Signal Rust that a local note changed so the live loop debounces and
 *  auto-pushes the edit to peers. Fire-and-forget and non-blocking on the
 *  Rust side — a no-op when not connected / no live task is running. The
 *  Activity wires this to every [NotesStore] mutation via
 *  [NotesStore.onLocalChange]. Mirrors the iOS `SyncManager.noteChanged`. */
fun SyncManager.noteChanged() {
    if (!vaultSyncPaused && !storageMigrationGate.isMigrationStarted) client?.noteChanged()
}

/** Re-open the live stream after returning to the foreground (no-op if not
 *  connected or already live). Fire-and-forget from the Activity lifecycle. */
fun SyncManager.resumeLiveAsync() {
    inForeground = true
    scope.launch {
        storageMigrationGate.runAccessIfAvailable {
            if (vaultSyncPaused) return@runAccessIfAvailable
            val c = client ?: return@runAccessIfAvailable
            if (!connected || liveListener != null) return@runAccessIfAvailable
            try {
                startLiveInForeground { startLiveWithNewListener(c) }
            } catch (e: Exception) {
                lastErrorDiagnostic = describe(e)
                errorMessage = LocalizedMessage("sync.errors.liveUnavailable")
            }
        }
    }
}

/** Runs [start] (the client's `startLive`) unless the app is in the
 *  background now. Both callers wait first — on the gate, or on the connect's
 *  first cycle — and a pause during that wait has already stopped live sync,
 *  which Rust cannot know a start queued behind it was meant to stay stopped
 *  for. The next [resumeLiveAsync] starts it instead. → live-sync.md */
internal suspend fun SyncManager.startLiveInForeground(start: suspend () -> Unit) {
    if (inForeground && !vaultSyncPaused) start()
}

/** Starts live sync with a fresh listener, which becomes [SyncManager.liveListener]. */
internal suspend fun SyncManager.startLiveWithNewListener(c: SyncClient) {
    val listener = LiveListener()
    liveListener = listener
    // In the manager's scope: a caller cancelled mid-call (Settings closed
    // during a connect) must not drop the listener of a task Rust installed.
    scope.async {
        // Queued behind a stop that already retired this start: nothing to do.
        if (liveListener !== listener) return@async
        try {
            c.startLive(listener)
        } catch (e: Exception) {
            if (liveListener === listener) liveListener = null
            throw e
        }
    }.await()
}

/** Tear down the live stream (e.g. app backgrounded). Keeps the session.
 *  The graceful stop lets a cycle in flight finish rather than dropping it
 *  after the server took its upload; it runs in [SyncManager.scope], which
 *  outlives the activity's stop. → live-sync.md */
fun SyncManager.pauseLive() {
    inForeground = false
    // Storage migration owns a graceful stop. An onStop callback landing
    // between the synchronous latch and quiescence must not abort that task.
    if (storageMigrationGate.isMigrationStarted) return
    val c = client
    live = false
    liveListener = null // retired: its late callbacks no longer count
    if (c != null) launchGracefulStop(c)
}

/** Synchronously reject new sync work before migration starts. The later
 * suspend step drains work and performs a graceful stop. */
fun SyncManager.beginStorageMigration() {
    storageMigrationGate.beginMigration()
}

/** Stop live sync and wait for any connect/manual cycle already in flight. */
suspend fun SyncManager.quiesceForStorageMigration() {
    storageMigrationGate.runMigration {
        drainStorageSync()
        if (notesFolderMissing) forgetSession()
    }
}

/** Re-enable the old session when vault migration or preference commit fails. */
fun SyncManager.resumeAfterStorageMigrationFailure() {
    storageMigrationGate.resume()
    if (notesFolderMissing && client != null) stopForMissingNotesFolder()
    if (bindings.started.isNotEmpty()) resumeLiveAsync()
}

/** Silent reconnect with the persisted session at startup [sync.md:91].
 *  Fire-and-forget, off-main — never gates render (M1). Failures surface via
 *  [statusMessage]/[lastErrorDiagnostic] but do NOT wipe what is stored (the
 *  server may simply be unreachable); a hosted connect and an explicit
 *  [disconnect] are what clear the password, and only an explicit sign out
 *  clears the hosted secrets.
 *
 *  A self-hosted vault is the one with a password to reconnect with; a
 *  hosted vault has none and is recognized instead by the two secrets Rust
 *  saved. Both are local reads — no request of any kind — so a launch with
 *  no network still knows which kind of vault this is, and a restart
 *  resumes sync **without Settings ever being opened**.
 *
 *  [restoreBranch] owns the choice, including the one device that answers
 *  to both; read its doc before changing the order here. → sync.md */
fun SyncManager.restoreSession(notesRoot: String) {
    scope.launch { restoreSessionNow(notesRoot) }
}

/** [restoreSession], for a caller that must know when it has finished. */
internal suspend fun SyncManager.restoreSessionNow(notesRoot: String) {
    storageMigrationGate.runAccessIfAvailable { restoreSessionLocked(notesRoot) }
}

private suspend fun SyncManager.restoreSessionLocked(notesRoot: String): Unit {
    if (vaultSyncPaused || connected) return
    withContext(Dispatchers.IO) { CrashReporter.installRustPanicHook() }
    if (vaultSyncPaused) return
    val setup = makeHostedSetup(notesRoot)
    val hasHostedVault: Boolean
    val password: String?
    try {
        hasHostedVault = setup?.hasSavedVault() == true
        password = if (hasHostedVault) null else withContext(Dispatchers.IO) { secure?.loadPasswordStrictly() }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        reportRestoreFailure(e)
        return
    }
    if (vaultSyncPaused) return
    when (restoreBranch(password != null, hasHostedVault)) {
        RestoreBranch.HOSTED -> connectHostedLocked(notesRoot, checkNotNull(setup))
        RestoreBranch.SELF_HOSTED -> connectAndSyncLocked(notesRoot, checkNotNull(password), savedServerUrl())
        RestoreBranch.NOTHING -> Unit
    }
}

suspend fun SyncManager.disconnectForReset() {
    storageMigrationGate.beginMigration()
    storageMigrationGate.runMigration {
        awaitDrainingStops()
        client?.stopLiveAndWait()
        disconnect()
    }
}

fun SyncManager.finishReset() { storageMigrationGate.resume() }

/** Whether a self-hosted password is saved. It is app-wide, unlike hosted
 *  sync's secrets, which are kept per notes folder. */
suspend fun SyncManager.hasSavedPassword(): Boolean =
    withContext(Dispatchers.IO) { secure?.hasPassword() == true }

internal suspend fun SyncManager.drainForFolderHandoff() {
    beginStorageMigration()
    storageMigrationGate.runMigration { drainStorageSync() }
}

private suspend fun SyncManager.drainStorageSync() {
    awaitDrainingStops()
    client?.stopLiveAndWait()
    live = false
    liveListener = null
}

internal suspend fun SyncManager.endForFolderSwitch() {
    if (sessionMode == SyncManager.SessionMode.SELF_HOSTED) tearDownSession() else forgetSession()
    retireProcessSyncManager()
}

suspend fun SyncManager.disconnect() {
    tearDownSession()
    // An explicit disconnect is where the USER wipes the stored password;
    // the other places it goes are Rust's `connect_sync` when a hosted
    // session starts (docs/spec/sync.md, "Exactly one sync credential") and
    // `MainActivity.chooseStorage`, a folder opened with none open.
    withContext(Dispatchers.IO) { runCatching { secure?.clearPassword() } }
}

/** Ends the session this manager is holding, for real: Rust stops the live
 *  loop and demotes this vault's sync state, and nothing local is left
 *  pointing at a client that is gone. Touches no stored secret — the
 *  explicit [disconnect] adds the password clear, and the hosted switch
 *  leaves it to Rust's `connect_sync`. Mirrors iOS `tearDownSession`. */
internal suspend fun SyncManager.tearDownSession() {
    try { client?.disconnect() } catch (_: Exception) {} // also stops live in Rust
    forgetSession()
}

/** Drops this manager's view of a session, without touching disk or any
 *  secret — what is left to do once Rust has revoked and demoted one. */
internal fun SyncManager.forgetSession() {
    client = null
    liveListener = null
    sessionMode = null
    connected = false
    live = false
    healing = false  // clear any stalled heal so a future session can heal
    lastErrorDiagnostic = null
    pairing.reset()
    statusMessage = LocalizedMessage("sync.status.notConnected")
    errorMessage = null
}

internal fun SyncManager.describe(e: Exception): String = when (e) {
    is SyncException.Http -> "HTTP: ${e.v1}"
    is SyncException.Crypto -> "Crypto: ${e.v1}"
    is SyncException.Io -> "IO: ${e.v1}"
    is SyncException.Auth -> "Auth: ${e.v1}"
    is SyncException.CollectionGone -> e.v1
    is SyncException.VaultMissing -> e.v1
    is SyncException.NotConnected -> "Not connected"
    else -> e.message ?: e.toString()
}
