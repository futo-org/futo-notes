package com.futo.notes

import com.futo.notes.localization.LocalizedMessage
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import uniffi.futo_notes_ffi.NoHandle
import uniffi.futo_notes_ffi.SyncClient
import uniffi.futo_notes_ffi.SyncEventListener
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
        override suspend fun startLive(listener: SyncEventListener) {
            liveStarts += 1
            listeners += listener
        }
        override fun stopLive() { abruptStops += 1 }
        override suspend fun stopLiveAndWait() {
            gracefulStops += 1
            stopFinished.await()
        }
    }

    @Before
    fun mainIsTheTestThread() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun restoreMain() {
        Dispatchers.resetMain()
        SyncManager.lastStop = null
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
        mgr.onLocalTreeChanged = { projected += 1 }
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

    /** A manager built for a recreated activity opens its session on the same
     *  vault only after the previous activity's backgrounding stop finished. */
    @Test
    fun aRecreatedActivitysRestoreWaitsForTheBackgroundingStop() = runTest {
        val old = SyncManager()
        val client = StandInClient()
        old.client = client
        old.connected = true
        old.pauseLive()

        val fresh = SyncManager()
        val restored = CompletableDeferred<Unit>()
        fresh.makeHostedSetup = { restored.complete(Unit); null }
        fresh.restoreSession("/vault")
        // The restore hops to IO on a real thread, so wall-clock bounds the check.
        val early = withContext(Dispatchers.Default) { withTimeoutOrNull(300) { restored.await() } }
        assertNull("restored while the old stop was still running", early)

        client.stopFinished.complete(Unit)
        withContext(Dispatchers.Default) { withTimeout(5_000) { restored.await() } }
    }
}
