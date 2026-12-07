package com.futo.notes.sync.hosted

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.futo_notes_ffi.SignInFlow

/** The end of the wizard is a running sync, against the stand-ins in HostedSetupStandIns.kt. */
class HostedSetupConnectTest {
    // ── The end of the wizard is a running sync ──────────────────────────

    @Test
    fun `reaching ready starts the sync, once`() = runBlocking {
        val setup = unlockedSetup()
        val session = StandInSession()
        val wizard = model(setup, session = session)

        wizard.load()

        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(1, session.connects)
    }

    @Test
    fun `a second read at ready does not start a second sync`() = runBlocking {
        val setup = unlockedSetup()
        val session = StandInSession()
        val wizard = model(setup, session = session)

        wizard.load()
        // The account card's one detour — a new recovery key, saved — ends in
        // another read of the same step.
        repeat(2) {
            wizard.newRecoveryKey()
            wizard.recoveryKeySaved = true
            wizard.confirmRecoveryKeySaved()
        }

        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(1, session.connects)
    }

    @Test
    fun `a door landing on ready starts the sync`() = runBlocking {
        for (door in listOf("recoveryKey", "pairing")) {
            val setup = lockedSetup()
            val session = StandInSession()
            val wizard = model(setup, session = session)

            wizard.load()
            assertEquals(HostedScreen.UNLOCK, wizard.screen)
            assertEquals("a locked device started a sync it cannot run", 0, session.connects)

            when (door) {
                "recoveryKey" -> {
                    wizard.chooseDoor(UnlockDoor.RECOVERY_KEY)
                    wizard.unlockWithRecoveryKey(setup.recoveryKey)
                }
                else -> {
                    wizard.chooseDoor(UnlockDoor.SCAN)
                    wizard.showPairingCode()
                }
            }

            assertEquals("$door did not reach the account card", HostedScreen.ACCOUNT, wizard.screen)
            assertEquals("$door did not start a sync", 1, session.connects)
        }
    }

    @Test
    fun `creating a vault starts the sync only once the recovery key is confirmed`() = runBlocking {
        val setup = StandInSetup()
        val session = StandInSession()
        val wizard = model(setup, session = session)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        wizard.subscribe()
        wizard.createVault()
        assertEquals(HostedScreen.RECOVERY_KEY, wizard.screen)
        assertEquals("a sync started before the key was saved", 0, session.connects)

        // Re-reading the step (a relaunch) stays on the save screen and still
        // does not connect.
        wizard.load()
        assertEquals(HostedScreen.RECOVERY_KEY, wizard.screen)
        assertEquals(0, session.connects)

        wizard.recoveryKeySaved = true
        wizard.confirmRecoveryKeySaved()

        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(1, session.connects)
    }

    @Test
    fun `signing out and back in starts the next session's sync`() = runBlocking {
        val setup = unlockedSetup()
        val session = StandInSession()
        val wizard = model(setup, session = session)

        wizard.load()
        assertEquals(1, session.connects)

        wizard.signOut()
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
        assertEquals(1, session.signOuts)

        // Signing in again lands on the account card, because the vault and
        // this device's key outlived the session.
        setup.deviceHoldsKey = true
        wizard.signInThroughTheBrowser(setup)

        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(2, session.connects)
    }

    @Test
    fun `the account card is re-read once the first sync has run`() = runBlocking {
        val setup = unlockedSetup()
        setup.status = null
        val session = StandInSession()
        // What the first cycle may change on the server. A card that never
        // asked again would sit on the reading from before it.
        val wizard = HostedSetupModel(
            makeSetup = { setup },
            shell = StandInShell(),
            signOutEffect = { setup.signOutHere() },
            forgetEffect = { setup.forgetHere() },
            connectEffect = {
                session.connects += 1
                setup.status = "active"
            },
            effectScope = effectScope(),
            probe = { SignInFlow.Hosted(sellsSubscriptions = true) },
            redirectUri = { "tech.futo.notes.dev:/sign-in" },
            log = {},
        )

        wizard.load()

        assertEquals(1, session.connects)
        assertEquals("active", wizard.billing?.status)
    }
}
