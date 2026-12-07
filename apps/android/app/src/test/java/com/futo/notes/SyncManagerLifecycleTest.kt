package com.futo.notes

import com.futo.notes.localization.LocalizedMessage
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import uniffi.futo_notes_ffi.ConnectInfo
import uniffi.futo_notes_ffi.NoHandle
import uniffi.futo_notes_ffi.SyncClient
import uniffi.futo_notes_ffi.SyncEventListener
import uniffi.futo_notes_ffi.SyncException
import uniffi.futo_notes_ffi.SyncSummary

/**
 * Live sync never starts while the app is in the background (live-sync.md).
 * A connect runs its first cycle before going live, and a foreground resume
 * can wait behind other sync work for the gate; a [SyncManager.pauseLive]
 * during either wait stops live sync first, so the start that follows must
 * not reopen the stream in the background — Rust cannot know it was meant to
 * stay stopped.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class SyncManagerLifecycleTest {
    /** The Rust client, as far as the manager can tell: the first cycle waits
     *  until the test lets it finish, and live starts are counted. */
    private class StandInClient : SyncClient(NoHandle) {
        val cycle = CompletableDeferred<SyncSummary>()
        var liveStarts = 0
        val listeners = mutableListOf<SyncEventListener>()
        var abruptStops = 0
        var gracefulStops = 0
        /** The graceful stop returns only once the test completes this. */
        val stopFinished = CompletableDeferred<Unit>()

        override suspend fun syncNow(): SyncSummary = cycle.await()
        /** When set, a live start returns only once the test completes it. */
        var startReturns: CompletableDeferred<Unit>? = null
        override suspend fun startLive(listener: SyncEventListener) {
            liveStarts += 1
            listeners += listener
            startReturns?.await()
        }
        override fun stopLive() { abruptStops += 1 }
        override suspend fun stopLiveAndWait() {
            gracefulStops += 1
            stopFinished.await()
        }
        var disconnects = 0
        /** Like Rust's, a disconnect waits for the cycle holding the vault. */
        override suspend fun disconnect() {
            disconnects += 1
            stopFinished.await()
        }
        /** When set, a connect refuses only once the test completes it. */
        var connectReturns: CompletableDeferred<Unit>? = null
        override suspend fun connect(password: String): ConnectInfo {
            connectReturns?.await()
            throw SyncException.Http("stand-in refuses")
        }
    }

    private val vault = "/vault"

    /** The manager a recreated activity gets, after its predecessor was
     *  backgrounded with a cycle still running on [client]. */
    private fun recreatedAfterBackgrounding(client: StandInClient): SyncManager {
        val first = SyncManager.forVault(vault, null, null)
        first.client = client
        first.connected = true
        first.sessionMode = SyncManager.SessionMode.SELF_HOSTED
        first.activityStarted("first activity")
        first.activityStopped("first activity") // graceful stop, still finishing
        val second = SyncManager.forVault(vault, null, null)
        assertSame("a recreated activity got a second manager for the vault", first, second)
        return second
    }

    @Before
    fun mainIsTheTestThread() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun restoreMain() {
        Dispatchers.resetMain()
        SyncManager.forgetProcessManager()
    }

    @Test
    fun backgroundedDuringAConnectsFirstCycleItDoesNotGoLiveUntilTheNextForeground() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        val connect = launch {
            mgr.afterConnect(client, SyncManager.SessionMode.HOSTED, LocalizedMessage("status"))
        }
        testScheduler.runCurrent() // the connect is now waiting on its first cycle

        mgr.pauseLive()
        client.cycle.complete(syncSummary())
        connect.join()
        assertEquals("live sync started in the background", 0, client.liveStarts)

        mgr.resumeLiveAsync()
        assertEquals(1, client.liveStarts)
    }

    @Test
    fun backgroundedWhileAResumeWaitsForTheGateItDoesNotGoLive() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        mgr.client = client
        mgr.connected = true

        mgr.storageMigrationGate.runAccess {
            mgr.resumeLiveAsync() // queued behind this access
            mgr.pauseLive()
        }
        assertEquals("live sync started in the background", 0, client.liveStarts)

        mgr.resumeLiveAsync()
        assertEquals(1, client.liveStarts)
    }

    @Test
    fun aForegroundConnectGoesLive() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        client.cycle.complete(syncSummary())
        mgr.afterConnect(client, SyncManager.SessionMode.HOSTED, LocalizedMessage("status"))
        assertEquals(1, client.liveStarts)
    }

    /** Backgrounding stops live sync gracefully, so a cycle in flight
     *  finishes instead of being dropped after the server took its upload. */
    @Test
    fun backgroundingStopsLiveSyncGracefully() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        mgr.client = client
        mgr.connected = true

        mgr.pauseLive()

        assertEquals(1, client.gracefulStops)
        assertEquals("backgrounding must not abort a cycle in flight", 0, client.abruptStops)
    }

    /** A quick foreground starts a new live task while the stopped one is
     *  still finishing: the old listener's late callbacks change nothing. */
    @Test
    fun aStoppedListenersLateCallbacksAreIgnored() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        mgr.client = client
        mgr.connected = true
        mgr.resumeLiveAsync()
        val old = client.listeners.single()
        old.onConnected()

        mgr.pauseLive() // its graceful stop is still running
        mgr.resumeLiveAsync()
        client.listeners.last().onConnected()
        old.onStopped()

        assertEquals(2, client.liveStarts)
        assertTrue("the old listener's onStopped turned live off", mgr.live)
    }

    /** Backgrounding retires the live listener: a late onConnected from the
     *  stopped task (it was mid-handshake) cannot mark live sync running, so
     *  the next foreground still starts it; a late summary is still projected,
     *  because that last cycle may have written a pulled change to disk. */
    @Test
    fun aRetiredListenerProjectsItsLastSummaryAndNothingElse() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        mgr.client = client
        mgr.connected = true
        var projected = 0
        mgr.attachStore("activity") { projected += 1 }
        mgr.resumeLiveAsync()
        val old = client.listeners.single()

        mgr.pauseLive()
        old.onConnected()
        old.onSynced(syncSummary(downloaded = 1u))

        assertEquals("a retired listener's onConnected turned live on", false, mgr.live)
        assertEquals("a retired listener's summary was not projected", 1, projected)
        mgr.resumeLiveAsync()
        assertEquals(2, client.liveStarts)
    }

    /** Codex case 1: a full reset on the recreated activity wipes the vault
     *  only after the cycle the backgrounding stop is finishing is done. */
    @Test
    fun aResetAfterRecreationWaitsForTheDrainingCycle() = runTest {
        val client = StandInClient()
        val mgr = recreatedAfterBackgrounding(client)

        val reset = launch { mgr.disconnectForReset() }
        testScheduler.runCurrent()
        assertTrue("the reset went ahead while the old pull was still writing", reset.isActive)

        client.stopFinished.complete(Unit)
        reset.join()
        assertEquals(1, client.disconnects)
        mgr.finishReset()
    }

    /** Codex case 2: a summary from the draining cycle reaches the recreated
     *  activity's store, including one that lands between the two. */
    @Test
    fun aDrainingCyclesSummaryReachesTheRecreatedStore() = runTest {
        val first = SyncManager.forVault(vault, null, null)
        val client = StandInClient()
        first.client = client
        first.connected = true
        val oldStore = mutableListOf<SyncSummary>()
        first.attachStore("first activity") { oldStore += it }
        first.activityStarted("first activity")
        val draining = client.listeners.single()
        first.activityStopped("first activity")
        first.detachActivity("first activity")

        draining.onSynced(syncSummary(downloaded = 1u)) // between the two activities
        val second = SyncManager.forVault(vault, null, null)
        val newStore = mutableListOf<SyncSummary>()
        second.attachStore("second activity") { newStore += it }
        first.detachActivity("first activity") // a late destroy leaves the new store attached
        draining.onSynced(syncSummary(downloaded = 2u))

        assertEquals("the old store was sent a summary", 0, oldStore.size)
        assertEquals(listOf(1u, 2u), newStore.map { it.downloaded })
    }

    /** Codex case 3: auth recovery on the recreated activity opens its new
     *  session only after the old one's cycle is done. */
    @Test
    fun aHealAfterRecreationWaitsForTheDrainingCycle() = runTest {
        val client = StandInClient()
        val mgr = recreatedAfterBackgrounding(client)
        var built = 0
        mgr.makeClient = { _, _ -> built += 1; StandInClient() }

        val heal = launch { mgr.connectAndSyncLocked(vault, "password") }
        testScheduler.runCurrent()
        assertEquals("a second session opened on the vault mid-cycle", 0, built)

        client.stopFinished.complete(Unit)
        heal.join()
        assertEquals(1, built)
    }

    /** A Disconnect cancelled by leaving Settings forgets the client while
     *  the backgrounding stop is still draining it; a reset after that must
     *  still wait for that cycle before it wipes the vault. */
    @Test
    fun aResetAfterACancelledDisconnectStillWaitsForTheDrainingCycle() = runTest {
        val client = StandInClient()
        val mgr = recreatedAfterBackgrounding(client)
        val disconnect = launch { mgr.disconnect() }
        testScheduler.runCurrent()
        disconnect.cancel()
        disconnect.join()

        var resetWhileDraining = false
        val reset = launch {
            mgr.disconnectForReset()
            resetWhileDraining = !client.stopFinished.isCompleted
        }
        testScheduler.runCurrent()
        // Without the wait the reset finishes on its own once the password
        // clear's real IO hop lands; with it, it never does before the release.
        withContext(Dispatchers.Default) { withTimeoutOrNull(2_000) { reset.join() } }

        client.stopFinished.complete(Unit)
        reset.join()
        assertFalse("the reset wiped the vault while the old pull was still writing", resetWhileDraining)
        mgr.finishReset()
    }

    /** A, B, A, B while A's cycle drains: the first B manager is retired with
     *  its restore in flight, and the second B manager opens its session
     *  only once that restore is over. Each root's manager is fresh, so none
     *  keeps an old server or session. */
    @Test
    fun aReplacedManagersRestoreFinishesBeforeTheNextOneOpens() = runTest {
        val a = SyncManager.forVault(vault, null, null)
        val drainingA = StandInClient()
        a.client = drainingA
        a.connected = true
        a.activityStarted("first activity")
        a.activityStopped("first activity") // graceful stop, still finishing
        val b1 = SyncManager.forVault("/b", null, null)
        val firstLogin = CompletableDeferred<Unit>()
        var builtByB1 = 0
        b1.makeClient = { _, _ -> builtByB1 += 1; StandInClient().also { it.connectReturns = firstLogin } }
        // Already inside its gate, as a restore reading the stored password is.
        val restore1 = launch {
            b1.storageMigrationGate.runAccess { b1.connectAndSyncLocked("/b", "password") }
        }
        testScheduler.runCurrent()

        val a2 = SyncManager.forVault(vault, null, null)
        assertTrue("a revisited root kept its old manager", a2 !== a)
        val b2 = SyncManager.forVault("/b", null, null)
        var builtByB2 = 0
        b2.makeClient = { _, _ -> builtByB2 += 1; StandInClient() }
        val queued = launch { b1.connectAndSync("/b", "password") } // on a retired manager
        val restore2 = launch { b2.connectAndSync("/b", "password") }
        drainingA.stopFinished.complete(Unit)
        testScheduler.runCurrent()
        assertEquals("the first restore did not reach its login", 1, builtByB1)
        assertEquals("a second restore opened on the vault mid-login", 0, builtByB2)

        firstLogin.complete(Unit)
        restore1.join()
        restore2.join()
        queued.join()
        assertEquals("a retired manager ran a queued restore", 1, builtByB1)
        assertEquals(1, builtByB2)
    }

    /** A's restore holds A's gate while it reads the stored password; the
     *  app switches to B, whose restore waits, and back again, retiring B.
     *  The wait for older managers comes before taking a gate, so B's
     *  retirement never waits behind B's restore and nothing deadlocks. */
    @Test
    fun twoRetirementsNeverWaitOnEachOther() = runTest {
        val a = SyncManager.forVault(vault, null, null)
        a.makeClient = { _, _ -> StandInClient() }
        val passwordRead = CompletableDeferred<Unit>()
        val restoreA = launch {
            a.storageMigrationGate.runAccess {
                passwordRead.await()
                a.connectAndSyncLocked(vault, "password")
            }
        }
        testScheduler.runCurrent()

        val b = SyncManager.forVault("/b", null, null) // retires A
        b.makeClient = { _, _ -> StandInClient() }
        val restoreB = launch { b.connectAndSync("/b", "password") }
        testScheduler.runCurrent()
        SyncManager.forVault(vault, null, null) // retires B

        passwordRead.complete(Unit)
        restoreA.join()
        restoreB.join()
    }

    /** Codex case 4: the recreated activity holds the session already open,
     *  so Settings offers no second Connect and the silent restore opens none. */
    @Test
    fun aRecreatedActivityOpensNoSecondSession() = runTest {
        val client = StandInClient()
        val mgr = recreatedAfterBackgrounding(client)
        var built = 0
        mgr.makeClient = { _, _ -> built += 1; StandInClient() }
        val restoreAsked = CompletableDeferred<Unit>()
        mgr.makeHostedSetup = { restoreAsked.complete(Unit); null }

        mgr.restoreSession(vault)
        testScheduler.runCurrent()

        assertTrue("Settings would offer Connect", mgr.connected)
        assertSame(client, mgr.client)
        assertEquals(0, built)
        assertTrue("the restore looked for a session to open", !restoreAsked.isCompleted)
        mgr.activityStarted("second activity")
        assertEquals("the recreated activity did not resume live sync", 2, client.liveStarts)
    }

    /** A recreation that starts the new activity before stopping the old one
     *  never pauses live sync. */
    @Test
    fun theOldActivitysLateStopDoesNotPauseTheNewOne() = runTest {
        val mgr = SyncManager.forVault(vault, null, null)
        val client = StandInClient()
        mgr.client = client
        mgr.connected = true
        mgr.activityStarted("old")
        mgr.activityStarted("new")
        mgr.activityStopped("old")
        assertEquals(0, client.gracefulStops)
        mgr.activityStopped("new")
        assertEquals(1, client.gracefulStops)
    }

    @Test
    fun anotherVaultGetsItsOwnManagerAndStopsTheOld() = runTest {
        val old = SyncManager.forVault(vault, null, null)
        val client = StandInClient()
        old.client = client
        val other = SyncManager.forVault("/elsewhere", null, null)
        assertTrue(other !== old)
        assertEquals(1, client.gracefulStops)
    }

    /** A start asked for but not yet connected counts: a resume queued behind
     *  a connect must not start a second task, which Rust would start by
     *  aborting the first one mid-cycle. */
    @Test
    fun aResumeBeforeTheStreamConnectsStartsNoSecondTask() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        client.cycle.complete(syncSummary())
        mgr.afterConnect(client, SyncManager.SessionMode.HOSTED, LocalizedMessage("status"))
        mgr.resumeLiveAsync() // onConnected has not arrived yet
        assertEquals(1, client.liveStarts)
    }

    /** The vault opened after the app went to the background (startup
     *  recovery is async): the restore's connect does not go live. */
    @Test
    fun aVaultBoundWhileBackgroundedDoesNotGoLive() = runTest {
        val mgr = SyncManager.forVault(vault, null, null)
        mgr.bindActivity("activity", started = false)
        val client = StandInClient()
        client.cycle.complete(syncSummary())
        mgr.afterConnect(client, SyncManager.SessionMode.HOSTED, LocalizedMessage("status"))
        assertEquals("live sync started in the background", 0, client.liveStarts)
        mgr.activityStarted("activity")
        assertEquals(1, client.liveStarts)
    }

    /** Two activities with the vault open both get each summary. */
    @Test
    fun everyAttachedStoreGetsTheSummary() = runTest {
        val mgr = SyncManager.forVault(vault, null, null)
        val a = mutableListOf<SyncSummary>()
        val b = mutableListOf<SyncSummary>()
        mgr.attachStore("a") { a += it }
        mgr.attachStore("b") { b += it }
        mgr.detachActivity("b")
        mgr.reportLocalTreeChanged(syncSummary(downloaded = 1u))
        assertEquals(1, a.size)
        assertEquals(0, b.size)
    }

    /** Settings closing mid-connect cancels the caller, not the start: the
     *  task Rust installed keeps a listener whose callbacks count. */
    @Test
    fun aCancelledCallerKeepsTheListenerOfTheTaskItStarted() = runTest {
        val mgr = SyncManager()
        val client = StandInClient()
        client.startReturns = CompletableDeferred()
        mgr.client = client
        mgr.connected = true
        val caller = launch { mgr.startLiveWithNewListener(client) }
        testScheduler.runCurrent()
        caller.cancel()
        client.startReturns!!.complete(Unit)
        testScheduler.runCurrent()
        client.listeners.single().onConnected()
        assertTrue("the running task's callbacks are ignored", mgr.live)
    }

    /** A Settings Connect queued behind a restore that connected opens no
     *  second session. */
    @Test
    fun aConnectQueuedBehindASuccessfulRestoreOpensNothing() = runTest {
        val mgr = SyncManager()
        mgr.client = StandInClient()
        mgr.connected = true
        var built = 0
        mgr.makeClient = { _, _ -> built += 1; StandInClient() }
        mgr.connectAndSync(vault, "password")
        assertEquals(0, built)
    }
}
