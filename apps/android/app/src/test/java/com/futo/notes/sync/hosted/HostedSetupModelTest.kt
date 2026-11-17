package com.futo.notes.sync.hosted

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.futo_notes_ffi.SignInFlow
import uniffi.futo_notes_ffi.HostedPortalSurface
import uniffi.futo_notes_ffi.WriteRefusal

/**
 * The Android wizard, driven against a stand-in for Rust's state machine.
 *
 * The stand-in derives its step from the same four facts Rust does — is there a
 * session, does the vault have key material, does this device hold the key, may
 * the account write — so a test that walks a wizard shape is testing that the
 * shell *follows* those facts rather than counting screens of its own.
 */
class HostedSetupModelTest {
    // ── The two wizard shapes ────────────────────────────────────────────

    @Test
    fun `a fresh account walks sign in, subscribe, vault password, recovery key, account`() =
        runBlocking {
            val setup = StandInSetup()
            val shell = StandInShell()
            val wizard = model(setup, shell)

            wizard.load()
            assertEquals(HostedScreen.SIGN_IN, wizard.screen)

            wizard.signInThroughTheBrowser(setup)
            assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
            assertEquals(listOf("https://accounts.example/authorize"), shell.openedUrls)

            wizard.subscribe()
            assertEquals(HostedScreen.CREATE_VAULT, wizard.screen)
            assertEquals(2, shell.openedUrls.size)

            wizard.createVault("a long enough one")
            assertEquals(HostedScreen.RECOVERY_KEY, wizard.screen)
            assertEquals(setup.recoveryKey, wizard.recoveryKey)

            wizard.recoveryKeySaved = true
            wizard.continueAfterRecoveryKey()
            assertEquals(HostedScreen.ACCOUNT, wizard.screen)
            assertEquals("person@futo.org", wizard.email)
            assertNull(wizard.errorMessage)
        }

    @Test
    fun `an account that already has a vault walks sign in, unlock, account`() = runBlocking {
        val setup = StandInSetup().apply {
            vaultHasKeyMaterial = true
            entitled = true
        }
        val wizard = model(setup)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        assertEquals(HostedScreen.UNLOCK, wizard.screen)

        wizard.unlockWithPassword("a long enough one")
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertTrue(setup.calls.contains("unlockWithVaultPassword"))
        // No subscribe step in this shape: reads are never entitlement-gated.
        assertFalse(setup.calls.contains("beginCheckout"))
    }

    @Test
    fun `the recovery-key door reaches the same account screen`() = runBlocking {
        val setup = StandInSetup().apply {
            vaultHasKeyMaterial = true
            entitled = true
        }
        val wizard = model(setup)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        wizard.chooseDoor(UnlockDoor.RECOVERY_KEY)
        wizard.unlockWithRecoveryKey("abcd efgh jkmn pqrs tvwx yz01 2345")

        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertTrue(setup.calls.contains("unlockWithRecoveryKey"))
    }

    // ── Where the wizard's position comes from ───────────────────────────

    @Test
    fun `the step is read from the state machine, never remembered here`() = runBlocking {
        val setup = unlockedSetup()

        val wizard = model(setup)
        wizard.load()
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)

        // The same facts a cold start would read, changed behind the shell's
        // back: a device that lost its key is on the unlock screen next time,
        // with nothing in Kotlin having been told.
        setup.deviceHoldsKey = false
        wizard.load()
        assertEquals(HostedScreen.UNLOCK, wizard.screen)

        // And a brand-new model over the same facts lands in the same place —
        // there is no position to carry over.
        val coldStart = model(setup)
        coldStart.load()
        assertEquals(HostedScreen.UNLOCK, coldStart.screen)
    }

    @Test
    fun `a server without FUTO accounts says so instead of opening a tab`() = runBlocking {
        val shell = StandInShell()
        val wizard = model(StandInSetup(), shell, flow = SignInFlow.Password)

        wizard.load()

        assertEquals(HostedScreen.UNAVAILABLE, wizard.screen)
        assertTrue(shell.openedUrls.isEmpty())
    }

    @Test
    fun `a step cancelled because its screen went away reports nothing`() = runBlocking {
        val wizard = model(unlockedSetup())
        val step = launch(start = CoroutineStart.UNDISPATCHED) { wizard.step { awaitCancellation() } }
        assertTrue(wizard.busy)

        step.cancelAndJoin()

        assertNull(wizard.errorMessage)
        assertFalse(wizard.busy)
    }

    // ── The browser tab ──────────────────────────────────────────────────

    @Test
    fun `leaving the sign-in tab without a redirect forgets the sign-in`() =
        runBlocking {
            val setup = StandInSetup()
            val shell = StandInShell().apply { dismissImmediately = true }
            val wizard = model(setup, shell)

            wizard.load()
            wizard.signIn()

            assertEquals(HostedScreen.SIGN_IN, wizard.screen)
            assertNull(wizard.errorMessage)
            assertFalse(wizard.signingIn)
            // No redirect came back, so nothing will finish it: Rust forgets it.
            assertTrue(setup.calls.contains("cancelSignIn"))
        }

    @Test
    fun `the redirect finishes the sign-in it started`() = runBlocking {
        val setup = StandInSetup()
        val wizard = model(setup)

        wizard.load()
        wizard.signIn()
        assertTrue(wizard.signingIn)

        wizard.completeSignIn(REDIRECT)

        assertFalse(wizard.signingIn)
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
        assertFalse(setup.calls.contains("cancelSignIn"))
    }

    @Test
    fun `pressing Cancel on the screen takes the tab down too`() = runBlocking {
        val setup = StandInSetup()
        val shell = StandInShell()
        val wizard = model(setup, shell)

        wizard.load()
        wizard.cancelWaiting()

        assertEquals(1, setup.cancelWaitCount)
        assertTrue(shell.closes >= 1)
        assertFalse(wizard.signingIn)
        assertFalse(wizard.checkingOut)
    }

    @Test
    fun `an account that is already entitled skips checkout entirely`() = runBlocking {
        val setup = StandInSetup()
        val shell = StandInShell()
        val wizard = model(setup, shell)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        setup.entitled = true
        wizard.subscribe()

        assertEquals(HostedScreen.CREATE_VAULT, wizard.screen)
        assertEquals(1, shell.openedUrls.size) // sign-in only
    }

    @Test
    fun `Manage subscription opens a portal URL minted for that press`() = runBlocking {
        val setup = unlockedSetup()
        val shell = StandInShell()
        val wizard = model(setup, shell)

        wizard.load()
        wizard.manageSubscription()

        assertEquals(listOf(setup.portalUrl), shell.openedUrls)
    }

    // ── The recovery key ─────────────────────────────────────────────────

    @Test
    fun `the recovery key is shown once and there is no way back to it`() = runBlocking {
        val setup = StandInSetup().apply { entitled = true }
        val shell = StandInShell()
        val wizard = model(setup, shell)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        wizard.createVault("a long enough one")
        assertEquals(setup.recoveryKey, wizard.recoveryKey)

        wizard.copyRecoveryKey()
        assertEquals(setup.recoveryKey, shell.clipboard)
        assertEquals(listOf("sync.hosted.recoveryKey.copied"), shell.announcements)

        wizard.shareRecoveryKey()
        assertEquals(setup.recoveryKey, shell.shared)

        wizard.recoveryKeySaved = true
        wizard.continueAfterRecoveryKey()
        assertNull(wizard.recoveryKey)
        assertFalse(wizard.recoveryKeySaved)

        // Asking the engine again is refused, so there is no second showing
        // even if a shell tried.
        wizard.createVault("a long enough one")
        assertNull(wizard.recoveryKey)
        assertEquals("sync.hosted.errors.vaultAlreadyExists", wizard.errorMessage?.path)
    }

    // ── Banners ──────────────────────────────────────────────────────────

    @Test
    fun `a lapsed subscription reads first and is told on its first refused write`() =
        runBlocking {
            val setup = StandInSetup().apply {
                signedIn = true
                vaultHasKeyMaterial = true
                deviceHoldsKey = true
                entitled = false
                status = "expired"
            }
            val wizard = model(setup)

            wizard.load()
            assertEquals(HostedScreen.ACCOUNT, wizard.screen)
            // A billing reading alone raises nothing (ADR 0014, decision 3).
            assertEquals(HostedBanner.NONE, wizard.banner)

            wizard.writeRefusal = WriteRefusal.SUBSCRIPTION_REQUIRED
            assertEquals(HostedBanner.SYNC_PAUSED, wizard.banner)
        }

    @Test
    fun `no banner while the wizard is still running`() = runBlocking {
        val setup = StandInSetup().apply {
            signedIn = true
            entitled = false
        }
        val wizard = model(setup)

        wizard.load()
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
        assertEquals(HostedBanner.NONE, wizard.banner)
    }

    // The one input: the last completed cycle's own 402, decided in Rust. It
    // is what makes the banner appear the moment the refused cycle ends.

    @Test
    fun `a refused cycle raises the banner with a healthy billing reading`() = runBlocking {
        val setup = unlockedSetup()
        val wizard = model(setup)

        wizard.load()
        assertEquals(HostedBanner.NONE, wizard.banner)

        wizard.writeRefusal = WriteRefusal.SUBSCRIPTION_REQUIRED
        assertEquals(HostedBanner.SYNC_PAUSED, wizard.banner)
    }

    @Test
    fun `a cycle that was not refused clears the banner`() = runBlocking {
        val setup = unlockedSetup()
        val wizard = model(setup)

        wizard.load()
        wizard.writeRefusal = WriteRefusal.SUBSCRIPTION_REQUIRED
        assertEquals(HostedBanner.SYNC_PAUSED, wizard.banner)

        wizard.writeRefusal = null
        assertEquals(HostedBanner.NONE, wizard.banner)
    }

    @Test
    fun `a refusal from the last account never greets the next one`() = runBlocking {
        val setup = StandInSetup().apply {
            signedIn = true
            entitled = false
        }
        val wizard = model(setup)

        wizard.load()
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)

        wizard.writeRefusal = WriteRefusal.SUBSCRIPTION_REQUIRED
        assertEquals(HostedBanner.NONE, wizard.banner)
    }

    // ── Region, deletion, devices (ADR 0014, decisions 4, 9, 10) ─────────

    @Test
    fun `the region is chosen once, and only after it is confirmed`() = runBlocking {
        val setup = StandInSetup().apply { region = null }
        val wizard = model(setup)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        assertEquals(HostedScreen.CHOOSE_REGION, wizard.screen)
        assertEquals(setup.regionList, wizard.regions)

        wizard.chooseRegion(setup.regionList.first())
        assertFalse(setup.calls.any { it.startsWith("chooseRegion") })
        wizard.cancelRegion()
        assertNull(wizard.proposedRegion)

        wizard.chooseRegion(setup.regionList.first())
        wizard.confirmRegion()
        assertTrue(setup.calls.contains("chooseRegion:us-east"))
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
    }

    @Test
    fun `deleting asks for a fresh sign-in, then deletes, and stops sync`() = runBlocking {
        val setup = unlockedSetup().apply { deleteNeedsReauth = true }
        val shell = StandInShell()
        val session = StandInSession()
        val wizard = model(setup, shell, session = session)

        wizard.load()
        wizard.deleteAccount()
        // Refused for want of a recent sign-in: the sign-in opens with reauthenticate.
        assertEquals(listOf(true), setup.reauthenticated)
        assertTrue(wizard.signingIn)
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)

        wizard.completeSignIn(REDIRECT)

        assertEquals(2, setup.calls.count { it == "deleteAccount" })
        assertEquals(HostedScreen.PENDING_DELETION, wizard.screen)
        assertEquals("2099-01-31T00:00:00Z", wizard.purgeAt)
        assertEquals(1, session.suspends)
    }

    @Test
    fun `signed out elsewhere, the running session ends so signing back in connects again`() = runBlocking {
        val setup = unlockedSetup()
        val session = StandInSession()
        val wizard = model(setup, session = session)

        wizard.load()
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(1, session.connects)

        // Revoked from another device, or the account deleted there.
        setup.signedIn = false
        wizard.load()
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
        assertEquals(1, session.sessionEnds)

        setup.signedIn = true
        wizard.load()
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(2, session.connects)
    }

    @Test
    fun `a re-authentication that fails never deletes on a later sign-in`() = runBlocking {
        val setup = unlockedSetup().apply { deleteNeedsReauth = true }
        val wizard = model(setup)

        wizard.load()
        wizard.deleteAccount()
        setup.nextFailure = uniffi.futo_notes_ffi.HostedException.SignInAccountChanged()
        wizard.completeSignIn(REDIRECT)
        assertEquals(1, setup.calls.count { it == "deleteAccount" })

        // Signed out and back in on the same screen: an ordinary sign-in.
        wizard.signOut()
        wizard.signInThroughTheBrowser(setup)

        assertEquals(1, setup.calls.count { it == "deleteAccount" })
        assertTrue(setup.deletion == null)
    }

    @Test
    fun `a pending deletion offers restore, and restoring syncs again`() = runBlocking {
        val setup = unlockedSetup().apply {
            deletion = uniffi.futo_notes_ffi.AccountDeletion("2099-01-01T00:00:00Z", "2099-01-31T00:00:00Z")
        }
        val session = StandInSession()
        val wizard = model(setup, session = session)

        wizard.load()
        assertEquals(HostedScreen.PENDING_DELETION, wizard.screen)
        assertEquals(0, session.connects)

        wizard.restoreAccount()

        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(1, session.connects)
    }

    @Test
    fun `revoking another device keeps this one, revoking this one signs out`() = runBlocking {
        val setup = unlockedSetup()
        val wizard = model(setup)

        wizard.load()
        wizard.openDevices()
        assertEquals(HostedScreen.DEVICES, wizard.screen)

        wizard.revokeDevice("other")
        assertEquals(listOf("this"), wizard.devices.map { it.id })
        assertEquals(HostedScreen.DEVICES, wizard.screen)

        wizard.revokeDevice("this")
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
    }

    // ── How the subscribe step may sell (ADR 0005, 0007, 0014) ───────────

    @Test
    fun `the play flavor never opens a web checkout or the web portal`() = runBlocking {
        val setup = StandInSetup()
        val shell = StandInShell()
        val wizard = model(setup, shell, surface = playSurface, portal = { HostedPortalSurface.NAME_WEBSITE })

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
        assertFalse(wizard.purchaseSurface!!.webCheckout)
        // A deployment with Play sells through Play, and names no website.
        assertFalse(wizard.offersStorePurchase)
        assertFalse(wizard.purchaseSurface!!.nameWebsite)

        wizard.subscribe()
        assertFalse(setup.calls.contains("beginCheckout"))

        setup.entitled = true
        wizard.checkSubscription()
        assertEquals(HostedScreen.CREATE_VAULT, wizard.screen)
        assertFalse(wizard.mayOpenPortal)
        wizard.manageSubscription()
        assertEquals(listOf("https://accounts.example/authorize"), shell.openedUrls)
    }

    // ── Forget this vault ────────────────────────────────────────────────

    @Test
    fun `a revoked device offers to forget its vault and then signs in afresh`() = runBlocking {
        // Signed out from another device: no session, but the key is still held.
        val setup = StandInSetup().apply {
            signedIn = false
            vaultHasKeyMaterial = true
            deviceHoldsKey = true
        }
        val session = StandInSession()
        val wizard = model(setup, session = session)

        wizard.load()
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
        assertTrue(wizard.holdsVault)

        wizard.forgetVault()
        assertEquals(1, session.forgets)
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
        assertFalse(wizard.holdsVault)
    }

    @Test
    fun `a device that never held a vault has nothing to forget`() = runBlocking {
        val wizard = model(StandInSetup())

        wizard.load()
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
        assertFalse(wizard.holdsVault)
    }
}
