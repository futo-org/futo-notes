package com.futo.notes.sync.hosted

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.futo_notes_ffi.HostedException

/** Sign out, failures, and the vault-password and recovery-key changes, against the stand-ins in HostedSetupStandIns.kt. */
class HostedSetupAccountTest {
    // ── Sign out and failures ────────────────────────────────────────────

    @Test
    fun `signing out returns the wizard to sign in`() = runBlocking {
        val setup = unlockedSetup()
        val wizard = model(setup)

        wizard.load()
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)

        wizard.signOut()

        assertTrue(setup.calls.contains("signOut"))
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
        assertTrue(wizard.email.isEmpty())
        assertNull(wizard.billing)
    }

    @Test
    fun `signing out then signs the browser out of the FUTO account`() = runBlocking {
        val setup = unlockedSetup()
        val shell = StandInShell()
        val wizard = model(setup, shell)

        wizard.load()
        wizard.signOut()

        // After this device is signed out, never before: the page is the
        // browser's half, and this device's half does not wait on it.
        assertTrue(setup.calls.indexOf("signOut") < setup.calls.indexOf("signedOutPage"))
        assertEquals(
            listOf("https://notes-sync.example/account/sign-out?redirect_uri=$RETURN"),
            shell.openedUrls,
        )
        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
    }

    @Test
    fun `a sign-out page that cannot open leaves the device signed out`() = runBlocking {
        val setup = unlockedSetup()
        val shell = StandInShell().apply { openFailure = IllegalStateException("no browser") }
        val wizard = model(setup, shell)

        wizard.load()
        wizard.signOut()

        assertEquals(HostedScreen.SIGN_IN, wizard.screen)
        assertNull(wizard.errorMessage)
    }

    @Test
    fun `manage FUTO account opens the account page for this account`() = runBlocking {
        val setup = unlockedSetup()
        val shell = StandInShell()
        val wizard = model(setup, shell)

        wizard.load()
        wizard.manageFutoAccount()

        assertTrue(setup.calls.contains("accountPage:user_2abc"))
        assertEquals(
            listOf("https://notes-sync.example/account?sub=user_2abc&redirect_uri=$RETURN"),
            shell.openedUrls,
        )
    }

    @Test
    fun `manage FUTO account opens nothing for a server that names no subject`() = runBlocking {
        val setup = unlockedSetup().apply { sub = "" }
        val shell = StandInShell()
        val wizard = model(setup, shell)

        wizard.load()
        wizard.manageFutoAccount()

        assertTrue(shell.openedUrls.isEmpty())
    }

    @Test
    fun `a failure is reported as a sentence and does not leave the screen busy`() = runBlocking {
        val setup = StandInSetup().apply {
            vaultHasKeyMaterial = true
            entitled = true
        }
        val wizard = model(setup)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        setup.nextFailure = HostedException.RecoveryKeyTypo()
        wizard.unlockWithRecoveryKey("ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2346")

        assertEquals("sync.hosted.errors.recoveryKeyTypo", wizard.errorMessage?.path)
        assertFalse(wizard.busy)
        assertEquals(HostedScreen.UNLOCK, wizard.screen)
    }

    @Test
    fun `an expired session is reported as sign in again, and the vault is not reset`() =
        runBlocking {
            val setup = unlockedSetup()
            val wizard = model(setup)

            wizard.load()
            setup.nextFailure = HostedException.SignInAgain()
            wizard.manageSubscription()

            assertEquals("sync.hosted.errors.signInAgain", wizard.errorMessage?.path)
            // Still the account screen — nothing about this looks like a reset.
            assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        }

    @Test
    fun `a failure clears when the next step succeeds`() = runBlocking {
        val setup = StandInSetup().apply {
            vaultHasKeyMaterial = true
            entitled = true
        }
        val wizard = model(setup)

        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        wizard.chooseDoor(UnlockDoor.RECOVERY_KEY)
        setup.nextFailure = HostedException.WrongRecoveryKey()
        wizard.unlockWithRecoveryKey("wrong")
        assertEquals("sync.hosted.errors.wrongRecoveryKey", wizard.errorMessage?.path)

        wizard.unlockWithRecoveryKey(setup.recoveryKey)
        assertNull(wizard.errorMessage)
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
    }

    // ── A new recovery key ───────────────────────────────────────────────

    @Test
    fun `a new recovery key reuses the save screen, marked a replacement`() = runBlocking {
        val setup = unlockedSetup()
        val wizard = model(setup)
        wizard.load()

        wizard.newRecoveryKey()

        assertEquals(HostedScreen.RECOVERY_KEY, wizard.screen)
        assertEquals(setup.replacementRecoveryKey, wizard.recoveryKey)
        assertTrue(wizard.recoveryKeyReplaced)
        assertFalse(wizard.recoveryKeySaved)
        assertFalse(wizard.settingUp)
    }

    @Test
    fun `confirming ends the replacement key, with no second copy to ask for`() = runBlocking {
        val setup = unlockedSetup()
        val session = StandInSession()
        val wizard = model(setup, session = session)
        wizard.load()
        wizard.newRecoveryKey()

        wizard.recoveryKeySaved = true
        wizard.confirmRecoveryKeySaved()

        assertNull(wizard.recoveryKey)
        assertFalse(wizard.recoveryKeyReplaced)
        assertEquals(HostedScreen.ACCOUNT, wizard.screen)
        assertEquals(1, setup.calls.count { it == "newRecoveryKey" })
        assertEquals(1, setup.calls.count { it == "confirmRecoveryKeySaved" })
        assertFalse(setup.hasUnsavedRecoveryKey())
        // Already syncing before the replacement: still one connect.
        assertEquals(1, session.connects)
    }

    @Test
    fun `a replacement key left unconfirmed comes back, still marked a replacement`() = runBlocking {
        val setup = unlockedSetup()
        model(setup).apply {
            load()
            newRecoveryKey()
        }

        val reopened = model(setup)
        reopened.load()

        assertEquals(HostedScreen.RECOVERY_KEY, reopened.screen)
        assertEquals(setup.replacementRecoveryKey, reopened.recoveryKey)
        assertTrue(reopened.recoveryKeyReplaced)
    }

    @Test
    fun `a locked device is told why, not left on a half screen`() = runBlocking {
        val wizard = model(lockedSetup())
        wizard.load()
        assertEquals(HostedScreen.UNLOCK, wizard.screen)

        wizard.newRecoveryKey()

        assertNull(wizard.recoveryKey)
        assertEquals("sync.hosted.errors.vaultLocked", wizard.errorMessage?.path)
    }
}
