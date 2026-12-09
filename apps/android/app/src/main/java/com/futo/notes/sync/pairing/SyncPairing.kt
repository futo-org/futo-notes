package com.futo.notes.sync.pairing

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.futo.notes.sync.hosted.pairingSecondsRemaining
import uniffi.futo_notes_ffi.AccessList
import uniffi.futo_notes_ffi.AccessSession
import uniffi.futo_notes_ffi.HostedException
import uniffi.futo_notes_ffi.Invite
import uniffi.futo_notes_ffi.InviteStatus
import uniffi.futo_notes_ffi.PairingAccess
import uniffi.futo_notes_ffi.PairingException
import uniffi.futo_notes_ffi.RevokeOutcome
import uniffi.futo_notes_ffi.ServerInfo
import uniffi.futo_notes_ffi.SessionAccess
import uniffi.futo_notes_ffi.SessionKind
import uniffi.futo_notes_ffi.SyncClient

/**
 * Agent pairing and Devices & access on a self-hosted server: the state the
 * Sync, Pair and Devices & access screens show. Every rule is Rust's
 * (`futo_notes_sync::pairing`, through [SyncClient]); this holds what Rust
 * answered and which step the person is on.
 *
 * Owned by `SyncManager`, not by a screen, so an invite outlives the screen it
 * was made on: leaving the Pair screen does not cancel it (it shows under
 * "Unused invites"), and the Sync screen's count does not reload from nothing
 * on every return.
 *
 * Main thread only, like the Compose state it is. [client] is read per call,
 * because a reconnect replaces the session.
 */
class SyncPairing(
    private val client: () -> SyncClient?,
    private val serverUrl: () -> String,
    private val fetchServerInfo: suspend (String) -> ServerInfo,
    /** Log the app's own session in again with the stored password; true
     *  when a fresh session is in [client]. A password session simply
     *  expires after 7 days, which the server answers with the same 401 as
     *  a removed one, so `AccessRemoved` here first means "log in again". */
    private val reauthenticate: suspend () -> Boolean = { false },
    /** Whether the session in [client] is the hosted account's. There,
     *  Remove goes through `HostedSetupClient.revokeSession` (it also removes
     *  this device, by signing it out) and a refused token is `SignInAgain`. */
    private val hosted: () -> Boolean = { false },
    /** The hosted revoke, through the manager so that revoking this device's
     *  own session forgets the running one exactly as sign out does. */
    private val revokeHosted: suspend (String) -> RevokeOutcome = { RevokeOutcome.REVOKED },
    /** A hosted session's token was refused: end the running session so the
     *  hosted card lands on "sign in again". Never a password retry. */
    private val signInAgain: () -> Unit = {},
) {
    enum class Step { CHOOSE, READY, CONNECTED, EXPIRED }

    /** How a Remove ended. [SIGNED_OUT]: it was this device's own hosted row,
     *  so the session is gone and the caller leaves for the Sync screen. */
    enum class Removal { FAILED, REMOVED, SIGNED_OUT }

    // ── Your server ────────────────────────────────────────────────────────
    /** What `GET /` said, or null before it answers (or when it could not). */
    var serverInfo by mutableStateOf<ServerInfo?>(null)
        private set

    /** The server is known to be too old to pair: its `GET /` lacked `pairing`,
     *  or creating an invite answered `ServerTooOld`. */
    val tooOldForPairing: Boolean
        get() = serverInfo?.pairing == false

    /** Whether the server can pair agents, as its access list said. True until
     *  that list is loaded: a hosted server from before pairing answers its
     *  sessions with `pairing = false`, and then there is nothing to pair with. */
    val pairingAvailable: Boolean
        get() = accessList?.pairing != false

    // ── Pair screen ────────────────────────────────────────────────────────
    var step by mutableStateOf(Step.CHOOSE)
        private set
    var access by mutableStateOf(PairingAccess.WRITE)
    var creating by mutableStateOf(false)
        private set
    var invite by mutableStateOf<Invite?>(null)
        private set
    /** The session the invite created, once it is used. */
    var connected by mutableStateOf<AccessSession?>(null)
        private set
    /** Catalog path of the last Pair-screen failure. */
    var pairError by mutableStateOf<String?>(null)
        private set

    // ── Devices & access ───────────────────────────────────────────────────
    var accessList by mutableStateOf<AccessList?>(null)
        private set
    var accessLoadFailed by mutableStateOf(false)
        private set
    var removeFailed by mutableStateOf(false)
        private set

    /** One pairing call on the current session. On self-hosted, retried once
     *  on a fresh login when the server no longer knows the session; on hosted
     *  a refused token ends the session (`SignInAgain`) and is never retried. */
    private suspend fun <T> call(block: suspend (SyncClient) -> T): T {
        val first = client() ?: throw PairingException.NotConnected()
        return try {
            block(first)
        } catch (e: PairingException.SignInAgain) {
            signInAgain()
            throw e
        } catch (e: PairingException.AccessRemoved) {
            if (hosted() || !reauthenticate()) throw e
            block(client() ?: throw e)
        }
    }

    /** Ask the server who it is. A failure leaves the version unknown and
     *  pairing offered: `createInvite` asks again and says `ServerTooOld`. */
    suspend fun loadServerInfo() {
        serverInfo = try {
            fetchServerInfo(serverUrl())
        } catch (e: PairingException) {
            null
        }
    }

    /** Start the Pair screen afresh. An invite already made stays alive on
     *  the server; this only stops showing it. */
    fun startPairing() {
        step = Step.CHOOSE
        access = PairingAccess.WRITE
        invite = null
        connected = null
        pairError = null
    }

    suspend fun createInvite() {
        if (creating) return
        if (client() == null) return
        creating = true
        pairError = null
        try {
            invite = call { it.createInvite(access) }
            step = Step.READY
        } catch (e: PairingException) {
            if (e is PairingException.ServerTooOld) {
                serverInfo = serverInfo?.copy(pairing = false)
                    ?: ServerInfo(version = "", authMode = "", pairing = false)
            }
            pairError = pairingErrorKey(e)
        } finally {
            creating = false
        }
    }

    /** One `invite_status` poll; the screen calls it every 2 s while visible. */
    suspend fun pollInvite() {
        val current = invite ?: return
        if (step != Step.READY) return
        val status = try {
            call { it.inviteStatus(current.id) }
        } catch (e: PairingException) {
            // A dropped poll is retried by the next one; only the session's
            // own end is worth showing, and the Sync screen shows that.
            return
        }
        // The answer may arrive after the person moved on.
        if (invite?.id != current.id) return
        when (val next = stepAfter(status)) {
            null -> Unit
            else -> {
                if (status is InviteStatus.Used) connected = status.session
                if (next == Step.CHOOSE) startPairing() else step = next
            }
        }
    }

    /** Cancel the invite on the Pair screen. The screen closes only when the
     *  server says it is Cancelled or Expired; an invite someone already used
     *  moves to the "Invite used" step, and a failed call keeps the screen
     *  open with the error. */
    suspend fun cancelInvite() {
        val current = invite ?: return
        val status = try {
            call { it.cancelInvite(current.id) }
        } catch (e: PairingException) {
            pairError = pairingErrorKey(e)
            return
        }
        pairError = null
        if (invite?.id != current.id) return
        when (status) {
            is InviteStatus.Used -> {
                connected = status.session
                step = Step.CONNECTED
            }
            else -> startPairing()
        }
    }

    suspend fun loadAccess() {
        if (client() == null) return
        try {
            accessList = call { it.accessList() }
            accessLoadFailed = false
        } catch (e: PairingException) {
            accessLoadFailed = true
        }
    }

    /** Cancel an unused invite from Devices & access, then reload the list:
     *  an invite that was used meanwhile shows there as the session it made. */
    suspend fun cancelPendingInvite(id: String) {
        try {
            call { it.cancelInvite(id) }
        } catch (_: PairingException) {
            // The reload below shows whether it is still there.
        }
        loadAccess()
    }

    /** Remove a row whose [AccessSession.removable] is true. On hosted,
     *  removing this device's own row signs it out. */
    suspend fun removeAccess(sessionId: String): Removal {
        if (client() == null) return Removal.FAILED
        return try {
            if (hosted()) {
                if (revokeHosted(sessionId) == RevokeOutcome.SIGNED_OUT) return Removal.SIGNED_OUT
            } else {
                call { it.removeAccess(sessionId) }
            }
            removeFailed = false
            loadAccess()
            Removal.REMOVED
        } catch (e: HostedException.SignInAgain) {
            signInAgain()
            removeFailed = true
            Removal.FAILED
        } catch (e: PairingException) {
            removeFailed = true
            Removal.FAILED
        } catch (e: HostedException) {
            removeFailed = true
            Removal.FAILED
        }
    }

    fun clearRemoveFailed() {
        removeFailed = false
    }

    fun session(id: String): AccessSession? = accessList?.sessions?.firstOrNull { it.id == id }

    /** Everything a disconnect makes meaningless. */
    fun reset() {
        serverInfo = null
        accessList = null
        accessLoadFailed = false
        removeFailed = false
        startPairing()
    }

    companion object {
        /** Where an invite's status moves the Pair screen, or null to keep
         *  waiting. A cancel from elsewhere (Devices & access) goes back to
         *  the choice, as a cancel here does. */
        fun stepAfter(status: InviteStatus): Step? = when (status) {
            InviteStatus.Pending -> null
            is InviteStatus.Used -> Step.CONNECTED
            InviteStatus.Expired -> Step.EXPIRED
            InviteStatus.Cancelled -> Step.CHOOSE
        }

        fun pairingErrorKey(e: PairingException): String = when (e) {
            is PairingException.Network -> "sync.pairing.errorNetwork"
            is PairingException.ServerTooOld -> "sync.serverInfo.tooOldForPairing"
            is PairingException.SignInAgain -> "sync.hosted.errors.signInAgain"
            else -> "sync.pairing.errorGeneric"
        }

        fun promptKey(access: PairingAccess): String = when (access) {
            PairingAccess.READ -> "sync.pairing.promptRead"
            PairingAccess.WRITE -> "sync.pairing.promptWrite"
        }

        /** The Sync screen's Devices & access count: every session and
         *  unused invite, the rows that screen lists. */
        fun accessCount(list: AccessList): Int = list.sessions.size + list.invites.size

        fun devices(list: AccessList): List<AccessSession> =
            list.sessions.filter { it.kind == SessionKind.DEVICE }

        fun agents(list: AccessList): List<AccessSession> =
            list.sessions.filter { it.kind == SessionKind.AGENT }

        /** "Read · all notes" / "Read and write · all notes". An agent is
         *  never `full`; a device is, and has no such line. */
        fun accessValueKey(access: SessionAccess): String = when (access) {
            SessionAccess.READ -> "sync.access.accessRead"
            else -> "sync.access.accessWrite"
        }

        fun agentSubtitleKey(access: SessionAccess): String = when (access) {
            SessionAccess.READ -> "sync.access.agentRead"
            else -> "sync.access.agentWrite"
        }

        fun inviteTitleKey(access: PairingAccess): String = when (access) {
            PairingAccess.READ -> "sync.access.inviteRead"
            PairingAccess.WRITE -> "sync.access.inviteWrite"
        }

        /** Epoch millis of an RFC 3339 timestamp, for the relative and
         *  absolute time formatters; null when it cannot be read. */
        fun epochMillis(timestamp: String): Long? = runCatching {
            java.time.OffsetDateTime.parse(timestamp, java.time.format.DateTimeFormatter.ISO_OFFSET_DATE_TIME)
                .toInstant().toEpochMilli()
        }.getOrNull()

        /** Whole minutes an unused invite has left, rounded up and never
         *  below 1, for "Expires in N minutes" on Devices & access: a live
         *  invite never reads as 0. */
        fun inviteMinutesLeft(expiresAt: String, nowMillis: Long): Int =
            maxOf(1, (pairingSecondsRemaining(expiresAt, nowMillis) + 59) / 60)

        /** Seconds the invite has left, for the mm:ss countdown. */
        fun secondsLeft(invite: Invite, nowMillis: Long): Int =
            pairingSecondsRemaining(invite.expiresAt, nowMillis)
    }
}
