package com.futo.notes

import com.futo.notes.localization.LocalizedMessage
import com.futo.notes.SyncManager.Companion.hostedConnectEntry
import com.futo.notes.SyncManager.Companion.needsPlatformTrust
import com.futo.notes.SyncManager.Companion.validateServerUrl
import com.futo.notes.SyncManager.Companion.wroteLocalChanges
import com.futo.notes.SyncManager.HostedConnectEntry
import com.futo.notes.SyncManager.SessionMode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.futo_notes_ffi.HostedException
import uniffi.futo_notes_ffi.HostedSetupClientInterface
import uniffi.futo_notes_ffi.RevokeOutcome
import uniffi.futo_notes_ffi.SyncClient

/** Connect (login + unwrap vault key), run an initial sync, then go live. */
suspend fun SyncManager.connectAndSync(notesRoot: String, password: String) {
    storageMigrationGate.runAccessIfAvailable {
        // A restore that held the gate may have connected meanwhile.
        if (!connected) connectAndSyncLocked(notesRoot, password)
    }
}

/** Connect while [storageMigrationGate] is already held by the caller. [serverUrl] is what
 *  the Settings field holds, which only a person pressing Connect answers for; a reconnect
 *  with the stored password passes [SyncManager.savedServerUrl] instead. */
internal suspend fun SyncManager.connectAndSyncLocked(
    notesRoot: String,
    password: String,
    serverUrl: String = this.serverUrl,
): Unit {
    if (vaultSyncPaused) return
    // Be forgiving about whitespace, but catch the common mistake of a
    // schemeless URL up front with an actionable message instead of letting
    // it surface as a cryptic transport error [sync.md].
    val url = serverUrl.trim()
    validateServerUrl(url)?.let { error ->
        lastErrorDiagnostic = error
        statusMessage = LocalizedMessage("sync.status.error")
        errorMessage = if (url.isEmpty()) {
            LocalizedMessage("sync.errors.enterServerUrl")
        } else {
            LocalizedMessage("sync.errors.addServerScheme")
        }
        return
    }
    if (needsPlatformTrust(url) && !PlatformTrust.isBound) {
        statusMessage = LocalizedMessage("sync.status.error")
        errorMessage = LocalizedMessage("sync.errors.secureConnectionUnavailable")
        return
    }
    busy = true
    lastErrorDiagnostic = null
    errorMessage = null
    statusMessage = LocalizedMessage("sync.status.connecting")
    this.notesRoot = notesRoot
    try {
        retireClient()
        val c = makeClient(notesRoot, url)
        val info = c.connect(password)
        // Persist the session so the next launch reconnects silently
        // [sync.md:91]. Keystore + prefs I/O — off the main thread.
        withContext(Dispatchers.IO) {
            // A password that did not persist costs the next launch's silent
            // reconnect, not this session: say so in the log and carry on —
            // without leaving an older password beside the new server address.
            runCatching { secure?.storePassword(password) }.onFailure {
                android.util.Log.e("FutoSync", "could not keep the sync password", it)
                runCatching { secure?.clearPassword() }
            }
            prefs?.edit()?.putString(Prefs.SYNC_SERVER_URL, url)?.apply()
        }
        afterConnect(
            c,
            SessionMode.SELF_HOSTED,
            LocalizedMessage(
                "sync.status.connectedAndSyncing",
                mapOf("authMode" to info.authMode),
            ),
        )
    } catch (e: Exception) {
        connected = client != null
        lastErrorDiagnostic = describe(e)
        statusMessage = LocalizedMessage("sync.status.error")
        errorMessage = failureMessage(e, "sync.errors.connectFailed")
    } finally {
        busy = false
    }
}

/** Before a connect opens a new session on this vault, the one this manager
 *  holds (a heal's expired session) and any a backgrounding stop is still
 *  draining stop and finish their cycles, so two sessions never write the
 *  vault at once. → live-sync.md */
internal suspend fun SyncManager.retireClient() {
    awaitDrainingStops()
    client?.stopLiveAndWait()
}

/**
 * The tail every connect shares, whichever door opened the session: adopt
 * the client, run one ORDINARY cycle, and go live. Hosted and self-hosted
 * differ only in how the client was authenticated — from here they are the
 * same `syncNow` path every later trigger goes through, not a second one
 * written for hosted. Mirrors iOS `SyncManager.afterConnect`.
 */
internal suspend fun SyncManager.afterConnect(
    c: SyncClient, mode: SessionMode, status: LocalizedMessage,
): Unit {
    client = c
    sessionMode = mode
    connected = true
    statusMessage = status
    if (vaultSyncPaused) return
    val initial = c.syncNow()
    applyOutcome(initial)
    // Refresh the list/editor if the initial (catch-up) sync changed
    // the local tree — pulls OR push-side merges (F2).
    if (wroteLocalChanges(initial)) reportLocalTreeChanged(initial)
    // Not if the app went to the background during that cycle: the next
    // foreground's resumeLiveAsync goes live instead.
    if (vaultSyncPaused) return
    startLiveInForeground { startLiveWithNewListener(c) }
}

// ── Hosted sessions ─────────────────────────────────────────────────────

/**
 * Connect the hosted session this device already holds: Rust hands the saved
 * vault key and session token to the engine, and one ordinary cycle runs.
 * Called when the wizard reaches `READY` — whichever door got it there — and
 * at every cold start that finds a saved vault.
 *
 * **Nothing is written to [SecureStore.storePassword].** A hosted device has
 * no password to store, and storing one would send the next
 * [restoreSession] down the self-hosted branch with a password no server
 * accepts. Mirrors iOS `SyncManager.connectHosted`.
 */
suspend fun SyncManager.connectHosted(notesRoot: String, setup: HostedSetupClientInterface) {
    storageMigrationGate.runAccessIfAvailable {
        connectHostedLocked(notesRoot, setup)
    }
}

internal suspend fun SyncManager.connectHostedLocked(
    notesRoot: String,
    setup: HostedSetupClientInterface,
): Unit {
    if (vaultSyncPaused) return
    val entry = hostedConnectEntry(connected, client != null, healing, sessionMode)
    if (entry == HostedConnectEntry.SKIP) return
    busy = true
    // Finishing hosted setup REPLACES a live self-hosted session, rather
    // than skipping the connect because one is running. The teardown is the
    // real one — Rust stops the live loop and demotes this vault's sync
    // state — because dropping the reference alone leaves an orphaned SSE
    // loop pulling into a vault this device no longer syncs that way.
    // Deliberately not [disconnect]: that also clears the stored password,
    // and the single owner of that rule is Rust's `connect_sync` below,
    // which clears it only once the hosted session is certain.
    if (entry == HostedConnectEntry.REPLACE_SELF_HOSTED) tearDownSession()
    lastErrorDiagnostic = null
    errorMessage = null
    statusMessage = LocalizedMessage("sync.status.connecting")
    this.notesRoot = notesRoot
    try {
        retireClient()
        val c = makeClient(notesRoot, setup.serverUrl())
        setup.connectSync(c)
        afterConnect(
            c, SessionMode.HOSTED, LocalizedMessage("sync.status.hostedConnectedAndSyncing"))
    } catch (e: HostedException) {
        if (e is HostedException.NotSignedIn && sessionMode == SessionMode.HOSTED) forgetSession()
        lastErrorDiagnostic = describe(e)
        applyHostedConnectFailure(e)
    } catch (e: Exception) {
        connected = client != null
        lastErrorDiagnostic = describe(e)
        statusMessage = LocalizedMessage("sync.status.error")
        errorMessage = LocalizedMessage("sync.errors.connectFailed")
    } finally {
        busy = false
    }
}

/**
 * A hosted connect that did not land is usually nothing to alarm anyone
 * about. `NotSignedIn` and `VaultLocked` mean the wizard is not finished —
 * the ordinary state of a device that never set hosted sync up — so they
 * read as not connected. A transport failure means the phone is offline:
 * the two secrets are still good and the next foreground or session heal
 * retries, so it takes the muted live line rather than the red one and
 * throws nothing away. Mirrors iOS `applyHostedConnectFailure`.
 */
internal fun SyncManager.applyHostedConnectFailure(e: HostedException) {
    connected = client != null
    when (e) {
        is HostedException.NotSignedIn, is HostedException.VaultLocked -> {
            statusMessage = LocalizedMessage("sync.status.notConnected")
        }
        is HostedException.Network -> {
            statusMessage = LocalizedMessage("sync.status.notConnected")
            errorMessage = LocalizedMessage("sync.errors.hostedOffline")
        }
        // Not retried and not healed: restoring the account is the remedy.
        is HostedException.AccountPendingDeletion -> {
            statusMessage = LocalizedMessage("sync.status.error")
            errorMessage = LocalizedMessage("sync.errors.accountPendingDeletion")
        }
        else -> {
            statusMessage = LocalizedMessage("sync.status.error")
            errorMessage = LocalizedMessage("sync.errors.connectFailed")
        }
    }
}

/**
 * Hosted sign out, routed through this manager so the session Rust revokes
 * is the one actually running. `signOut` stops live sync and demotes this
 * vault's state through the handle it is given — handed a throwaway, the
 * live loop would outlive the session it belongs to.
 */
suspend fun SyncManager.signOutHosted(notesRoot: String, setup: HostedSetupClientInterface) {
    val target = client ?: makeClient(notesRoot, setup.serverUrl())
    try {
        setup.signOut(target)
    } finally {
        // Whichever way this ended, Rust forgot the secrets and demoted the
        // vault before it could throw, so the manager must not go on
        // believing it holds a session.
        forgetSession()
    }
}

/**
 * "Forget this vault": Rust's sign-out sequence for a device that may no
 * longer be signed in. Like [signOutHosted], through the session actually
 * running, and the manager forgets its own however it ends. Mirrors iOS
 * `SyncManager.forgetHosted`.
 */
suspend fun SyncManager.forgetHosted(notesRoot: String, setup: HostedSetupClientInterface) {
    val target = client ?: makeClient(notesRoot, setup.serverUrl())
    try {
        setup.forgetVault(target)
    } finally {
        forgetSession()
    }
}

/**
 * Revokes one device's session through the session actually running, so that
 * revoking this device's own one stops its live loop exactly as sign out does.
 * Mirrors iOS `SyncManager.revokeHosted`.
 */
suspend fun SyncManager.revokeHosted(
    notesRoot: String,
    setup: HostedSetupClientInterface,
    sessionId: String,
): RevokeOutcome {
    val target = client ?: makeClient(notesRoot, setup.serverUrl())
    val outcome = setup.revokeSession(target, sessionId)
    if (outcome == RevokeOutcome.SIGNED_OUT) forgetSession()
    return outcome
}

/**
 * A hosted account scheduled for deletion: every sync request is refused
 * with a 403 until it is restored, so the session stops instead of retrying,
 * and nothing on disk is demoted — restoring picks up where it left off.
 * Nothing here heals. Mirrors iOS `SyncManager.suspendHosted`.
 */
fun SyncManager.suspendHosted() {
    if (sessionMode != SessionMode.HOSTED) return
    val c = client ?: return
    c.stopLive()
    forgetSession()
    statusMessage = LocalizedMessage("sync.status.error")
    errorMessage = LocalizedMessage("sync.errors.accountPendingDeletion")
}

/**
 * A hosted session that ended without this device asking — revoked from
 * another device, or its account deleted there: stop it and forget it, so the
 * next sign-in's connect starts a fresh one instead of skipping for a session
 * that is gone. Nothing on disk is demoted; the vault key stays. Mirrors iOS
 * `SyncManager.endHostedSession`.
 */
fun SyncManager.endHostedSession() {
    if (sessionMode != SessionMode.HOSTED) return
    val c = client ?: return
    c.stopLive()
    forgetSession()
}
