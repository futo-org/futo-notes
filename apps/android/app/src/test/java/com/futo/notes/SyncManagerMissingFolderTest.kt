package com.futo.notes

import java.nio.file.Files
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import uniffi.futo_notes_ffi.NoHandle
import uniffi.futo_notes_ffi.SyncClient
import uniffi.futo_notes_ffi.SyncEventListener

@OptIn(ExperimentalCoroutinesApi::class)
class SyncManagerMissingFolderTest {
    private class StandInClient : SyncClient(NoHandle) {
        var gracefulStops = 0
        val stopFinished = CompletableDeferred<Unit>()
        override suspend fun startLive(listener: SyncEventListener) {}
        override suspend fun stopLiveAndWait() {
            gracefulStops += 1
            stopFinished.await()
        }
    }

    private val folder = Files.createTempDirectory("sync-folder-test").toFile()
    private val vault = folder.absolutePath

    private fun aLiveManager(client: SyncClient): SyncManager {
        val mgr = SyncManager()
        mgr.client = client
        mgr.connected = true
        mgr.sessionMode = SyncManager.SessionMode.SELF_HOSTED
        return mgr
    }

    @Before
    fun mainIsTheTestThread() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun restoreMain() {
        folder.delete()
        Dispatchers.resetMain()
        SyncManager.forgetProcessManager()
    }

    @Test
    fun aVanishedFolderStopsLiveSyncThenDropsTheSession() = runTest {
        val client = StandInClient()
        val mgr = aLiveManager(client)

        mgr.haltForMissingNotesFolder()
        testScheduler.runCurrent()
        assertEquals(1, client.gracefulStops)
        assertNotNull("the session was dropped before live sync stopped", mgr.client)

        client.stopFinished.complete(Unit)
        mgr.halting?.join()
        assertNull(mgr.client)
        assertFalse(mgr.connected)
    }

    @Test
    fun migrationRetainsTheClientUntilItsGracefulStopCompletes() = runTest {
        val client = StandInClient()
        val mgr = aLiveManager(client)
        mgr.beginStorageMigration()

        mgr.haltForMissingNotesFolder()
        mgr.halting?.join()

        assertNotNull("the migration lost the client it must stop", mgr.client)
        client.stopFinished.complete(Unit)
        mgr.quiesceForStorageMigration()
        assertEquals(1, client.gracefulStops)
        assertNull(mgr.client)
    }

    @Test
    fun whileTheFolderIsGoneNothingConnects() = runTest {
        val mgr = SyncManager()
        var asked = 0
        mgr.makeHostedSetup = { asked += 1; null }
        mgr.haltForMissingNotesFolder()
        mgr.halting?.join()

        mgr.restoreSession(vault)
        mgr.connectAndSync(vault, "password")
        testScheduler.runCurrent()

        assertEquals("a restore looked for a session over a missing folder", 0, asked)
        assertFalse(mgr.busy)
        assertEquals("sync.status.notConnected", mgr.statusMessage.path)
    }

    @Test
    fun aNewActivityDoesNotRestoreSyncInTheHaltedProcess() = runTest {
        val manager = SyncManager.forVault(vault, null, null)
        var restoreAttempts = 0
        manager.makeHostedSetup = { restoreAttempts++; null }
        manager.haltForMissingNotesFolder()
        manager.halting?.join()

        val sameProcess = SyncManager.forVault(vault, null, null)
        sameProcess.activityStarted(Any())
        sameProcess.restoreSessionNow(vault)

        assertTrue(sameProcess.notesFolderMissing)
        assertEquals(0, restoreAttempts)
    }

    @Test
    fun restoreWaitsForSuccessfulVaultBootstrap() = runTest {
        val manager = SyncManager()
        var restoreAttempts = 0
        manager.makeHostedSetup = { restoreAttempts++; null }
        manager.vaultOpening = true

        manager.restoreSessionNow(vault)
        assertEquals(0, restoreAttempts)

        manager.vaultOpening = false
        manager.restoreSessionNow(vault)
        assertEquals(1, restoreAttempts)
    }

    @Test
    fun aReconnectWithTheStoredPasswordGoesToTheSavedServer() = runTest {
        val mgr = SyncManager()
        mgr.serverUrl = "http://127.0.0.1:1" // typed, not connected
        mgr.savedServerUrl = { "" }

        mgr.connectAndSyncLocked(vault, "password", mgr.savedServerUrl())

        assertEquals("sync.errors.enterServerUrl", mgr.errorMessage?.path)
    }
}
