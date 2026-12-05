package com.futo.notes.sync.pairing

import com.futo.notes.sync.pairing.SyncPairing.Step
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.futo_notes_ffi.AccessList
import uniffi.futo_notes_ffi.AccessSession
import uniffi.futo_notes_ffi.Invite
import uniffi.futo_notes_ffi.InviteStatus
import uniffi.futo_notes_ffi.NoHandle
import uniffi.futo_notes_ffi.PairingAccess
import uniffi.futo_notes_ffi.PairingException
import uniffi.futo_notes_ffi.PendingInvite
import uniffi.futo_notes_ffi.RevokeOutcome
import uniffi.futo_notes_ffi.ServerInfo
import uniffi.futo_notes_ffi.SessionAccess
import uniffi.futo_notes_ffi.SessionKind
import uniffi.futo_notes_ffi.SyncClient

/**
 * The Pair and Devices & access screens follow what Rust answers: the invite
 * screen moves only on the server's status, a server too old to pair turns the
 * pair row off, and the list is the server's list, split by kind.
 */
class SyncPairingTest {
    private val agent = AccessSession(
        id = "s-agent", kind = SessionKind.AGENT, access = SessionAccess.WRITE,
        deviceName = "dots agent on jfedora", createdAt = "2026-11-19T22:14:00Z",
        lastUsedAt = "2026-11-19T22:15:00Z", expiresAt = "", ip = "203.0.113.24", userAgent = "",
        current = false, removable = true,
    )
    private val phone = AccessSession(
        id = "s-phone", kind = SessionKind.DEVICE, access = SessionAccess.FULL,
        deviceName = "Pixel 8", createdAt = "2026-11-18T10:00:00Z",
        lastUsedAt = "2026-11-19T22:00:00Z", expiresAt = "", ip = null, userAgent = "",
        current = true, removable = false,
    )
    private val pending = PendingInvite("i-old", PairingAccess.READ, "2026-11-19T22:00:00Z", "2026-11-19T22:30:00Z")

    /** The Rust client as far as the screens can tell. */
    private class StandInClient : SyncClient(NoHandle) {
        var createFails: PairingException? = null
        var status: InviteStatus = InviteStatus.Pending
        /** What cancelling answers; null throws [cancelFails]. */
        var cancelAnswer: InviteStatus = InviteStatus.Cancelled
        var cancelFails: PairingException? = null
        var list = AccessList(emptyList(), emptyList(), true)
        var removeFails = false
        var listFails: PairingException? = null
        val cancelled = mutableListOf<String>()
        var created = 0

        override suspend fun createInvite(access: PairingAccess): Invite {
            createFails?.let { throw it }
            created += 1
            return Invite("i-$created", "http://10.0.2.2:3113/pair/t#s", access, "2026-11-19T22:14:00Z", "2026-11-19T22:44:00Z")
        }
        override suspend fun inviteStatus(id: String): InviteStatus = status
        override suspend fun cancelInvite(id: String): InviteStatus {
            cancelFails?.let { throw it }
            cancelled += id
            return cancelAnswer
        }
        var listReads = 0
        override suspend fun accessList(): AccessList {
            listReads += 1
            return listFails?.let { throw it } ?: list
        }
        override suspend fun removeAccess(sessionId: String) {
            if (removeFails) throw PairingException.Network("offline")
            list = list.copy(sessions = list.sessions.filterNot { it.id == sessionId })
        }
    }

    private fun pairing(
        client: StandInClient,
        info: suspend (String) -> ServerInfo = { ServerInfo("0.8.0", "password", true) },
    ) = SyncPairing(client = { client }, serverUrl = { "http://10.0.2.2:3113" }, fetchServerInfo = info)

    @Test
    fun `the invite screen waits on pending and turns into who connected once it is used`() = runTest {
        val client = StandInClient()
        val model = pairing(client)
        model.access = PairingAccess.READ
        model.createInvite()
        assertEquals(Step.READY, model.step)
        assertEquals(PairingAccess.READ, model.invite?.access)

        model.pollInvite()
        assertEquals(Step.READY, model.step)

        client.status = InviteStatus.Used(agent)
        model.pollInvite()
        assertEquals(Step.CONNECTED, model.step)
        assertEquals("dots agent on jfedora", model.connected?.deviceName)
    }

    @Test
    fun `an expired invite says so, and one cancelled elsewhere goes back to the choice`() = runTest {
        val client = StandInClient()
        val model = pairing(client)
        model.createInvite()
        client.status = InviteStatus.Expired
        model.pollInvite()
        assertEquals(Step.EXPIRED, model.step)

        model.startPairing()
        model.createInvite()
        client.status = InviteStatus.Cancelled
        model.pollInvite()
        assertEquals(Step.CHOOSE, model.step)
        assertNull(model.invite)
    }

    @Test
    fun `leaving the screen keeps the invite alive and Cancel invite ends it`() = runTest {
        val client = StandInClient()
        val model = pairing(client)
        model.createInvite()
        model.startPairing()
        assertTrue("reopening the Pair screen must not cancel", client.cancelled.isEmpty())
        assertEquals(PairingAccess.WRITE, model.access)

        model.createInvite()
        model.cancelInvite()
        assertEquals(listOf("i-2"), client.cancelled)
        assertEquals(Step.CHOOSE, model.step)
    }

    @Test
    fun `Cancel invite closes the screen only on Cancelled or Expired, and shows Used or the error`() = runTest {
        val client = StandInClient()
        val model = pairing(client)

        model.createInvite()
        client.cancelAnswer = InviteStatus.Expired
        model.cancelInvite()
        assertEquals(Step.CHOOSE, model.step)

        model.createInvite()
        client.cancelAnswer = InviteStatus.Used(agent)
        model.cancelInvite()
        assertEquals("a used invite is not hidden", Step.CONNECTED, model.step)
        assertEquals("dots agent on jfedora", model.connected?.deviceName)

        model.startPairing()
        model.createInvite()
        client.cancelFails = PairingException.Network("offline")
        model.cancelInvite()
        assertEquals("a failed cancel keeps the invite open", Step.READY, model.step)
        assertEquals("sync.pairing.errorNetwork", model.pairError)
    }

    @Test
    fun `an access list without invites support hides pairing`() = runTest {
        val client = StandInClient().apply { list = AccessList(listOf(phone), emptyList(), false) }
        val model = pairing(client)
        assertTrue("offered until the list says otherwise", model.pairingAvailable)
        model.loadAccess()
        assertFalse(model.pairingAvailable)
    }

    @Test
    fun `a server too old to pair turns the pair row off, from GET or from the invite`() = runTest {
        val old = pairing(StandInClient()) { ServerInfo("0.7.1", "password", false) }
        old.loadServerInfo()
        assertTrue(old.tooOldForPairing)

        val client = StandInClient().apply { createFails = PairingException.ServerTooOld() }
        val model = pairing(client) { throw PairingException.Network("down") }
        model.loadServerInfo()
        assertNull("an unreachable server's version is unknown", model.serverInfo)
        assertFalse("and pairing stays offered", model.tooOldForPairing)
        model.createInvite()
        assertTrue(model.tooOldForPairing)
        assertEquals(Step.CHOOSE, model.step)
        assertEquals("sync.serverInfo.tooOldForPairing", model.pairError)

        client.createFails = PairingException.Network("down")
        model.createInvite()
        assertEquals("sync.pairing.errorNetwork", model.pairError)
    }

    @Test
    fun `devices and agents are the server's sessions split by kind, and removing an agent reloads`() = runTest {
        val client = StandInClient().apply { list = AccessList(listOf(agent, phone), listOf(pending), true) }
        val model = pairing(client)
        model.loadAccess()
        val list = model.accessList!!
        assertEquals(3, SyncPairing.accessCount(list))
        assertEquals(listOf(phone), SyncPairing.devices(list))
        assertEquals(listOf(agent), SyncPairing.agents(list))
        assertEquals(agent, model.session("s-agent"))

        client.removeFails = true
        assertEquals(SyncPairing.Removal.FAILED, model.removeAccess("s-agent"))
        assertTrue(model.removeFailed)

        client.removeFails = false
        assertEquals(SyncPairing.Removal.REMOVED, model.removeAccess("s-agent"))
        assertFalse(model.removeFailed)
        assertEquals(emptyList<AccessSession>(), SyncPairing.agents(model.accessList!!))
    }

    @Test
    fun `a session the server forgot is logged in again and the call retried once`() = runTest {
        val expired = StandInClient().apply { listFails = PairingException.AccessRemoved() }
        val fresh = StandInClient().apply { list = AccessList(listOf(phone), emptyList(), true) }
        var current: SyncClient = expired
        var logins = 0
        val model = SyncPairing(
            client = { current },
            serverUrl = { "http://10.0.2.2:3113" },
            fetchServerInfo = { ServerInfo("0.8.0", "password", true) },
            reauthenticate = { logins += 1; current = fresh; true },
        )
        model.loadAccess()
        assertEquals(1, logins)
        assertFalse(model.accessLoadFailed)
        assertEquals(listOf(phone), model.accessList?.sessions)

        // Still refused after a fresh login: shown as a failure, not retried again.
        fresh.listFails = PairingException.AccessRemoved()
        current = expired
        model.loadAccess()
        assertEquals(2, logins)
        assertTrue(model.accessLoadFailed)
    }

    private fun hostedPairing(
        client: StandInClient,
        revoke: suspend (String) -> RevokeOutcome = { RevokeOutcome.REVOKED },
        onSignInAgain: () -> Unit = {},
        reauthenticate: suspend () -> Boolean = { false },
    ) = SyncPairing(
        client = { client },
        serverUrl = { "https://hosted.example" },
        fetchServerInfo = { ServerInfo("1.0.0", "hosted", true) },
        reauthenticate = reauthenticate,
        hosted = { true },
        revokeHosted = revoke,
        signInAgain = onSignInAgain,
    )

    @Test
    fun `on hosted Remove revokes through the hosted account, and removing this device ends there`() = runTest {
        val client = StandInClient().apply { list = AccessList(listOf(agent, phone), emptyList(), true) }
        val revoked = mutableListOf<String>()
        var outcome = RevokeOutcome.REVOKED
        val model = hostedPairing(client, revoke = { revoked += it; outcome })
        model.loadAccess()

        assertEquals(SyncPairing.Removal.REMOVED, model.removeAccess("s-agent"))
        assertEquals(listOf("s-agent"), revoked)
        assertEquals("the list is reloaded after a plain revoke", 2, client.listReads)

        val reads = client.listReads
        outcome = RevokeOutcome.SIGNED_OUT
        assertEquals(SyncPairing.Removal.SIGNED_OUT, model.removeAccess("s-phone"))
        assertEquals("a signed-out device has no session to reload through", reads, client.listReads)
    }

    @Test
    fun `a refused hosted token is sign in again, never a password retry`() = runTest {
        val client = StandInClient().apply { listFails = PairingException.SignInAgain() }
        var signedOutAgain = 0
        var logins = 0
        val model = hostedPairing(client, onSignInAgain = { signedOutAgain += 1 }, reauthenticate = { logins += 1; true })
        model.loadAccess()
        assertTrue(model.accessLoadFailed)
        assertEquals(1, signedOutAgain)

        // AccessRemoved on a hosted session never logs in with a password either.
        client.listFails = PairingException.AccessRemoved()
        model.loadAccess()
        assertEquals(0, logins)
        assertEquals("sync.hosted.errors.signInAgain", SyncPairing.pairingErrorKey(PairingException.SignInAgain()))
    }

    @Test
    fun `the prompt and rows read the catalog entry for their access`() {
        assertEquals("sync.pairing.promptRead", SyncPairing.promptKey(PairingAccess.READ))
        assertEquals("sync.pairing.promptWrite", SyncPairing.promptKey(PairingAccess.WRITE))
        assertEquals("sync.access.agentRead", SyncPairing.agentSubtitleKey(SessionAccess.READ))
        assertEquals("sync.access.accessWrite", SyncPairing.accessValueKey(SessionAccess.WRITE))
        assertEquals("sync.access.inviteRead", SyncPairing.inviteTitleKey(PairingAccess.READ))
        assertEquals(1_763_590_440_000L, SyncPairing.epochMillis("2025-11-19T22:14:00Z"))
        assertNull(SyncPairing.epochMillis("yesterday"))
        val now = SyncPairing.epochMillis("2026-11-19T22:00:00Z")!!
        assertEquals(30, SyncPairing.inviteMinutesLeft("2026-11-19T22:30:00Z", now))
        assertEquals("rounded up", 12, SyncPairing.inviteMinutesLeft("2026-11-19T22:11:01Z", now))
        assertEquals("a live invite never reads 0", 1, SyncPairing.inviteMinutesLeft("2026-11-19T22:00:05Z", now))
        assertEquals(1, SyncPairing.inviteMinutesLeft("2026-11-19T21:59:00Z", now))
    }
}
