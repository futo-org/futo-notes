package com.futo.notes.sync.hosted

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.futo_notes_ffi.BillingSource
import uniffi.futo_notes_ffi.BillingStatus
import uniffi.futo_notes_ffi.HostedException
import uniffi.futo_notes_ffi.HostedPortalSurface
import uniffi.futo_notes_ffi.HostedSetupClientInterface

/**
 * The subscribe step over a store purchase, on both flavors: what it offers,
 * and what each way a purchase ends puts on screen. The Play rules under it
 * are `PlayHostedPurchaseTest`, in the `play` flavor's tests.
 */
class HostedStorePurchaseModelTest {
    private class StandInStore(
        val offer: HostedStoreOffer? = HostedStoreOffer("$5.75"),
        val outcome: suspend (HostedSetupClientInterface) -> StorePurchaseOutcome = { StorePurchaseOutcome.Cancelled },
        val restored: suspend (HostedSetupClientInterface) -> BillingStatus? = { null },
    ) : HostedStorePurchase {
        val tokens = mutableListOf<String>()
        var restores = 0
        var manages = 0

        override suspend fun loadOffer() = offer

        override suspend fun purchase(setup: HostedSetupClientInterface, storeAccountToken: String): StorePurchaseOutcome {
            tokens += storeAccountToken
            return outcome(setup)
        }

        override suspend fun restore(setup: HostedSetupClientInterface): BillingStatus? {
            restores += 1
            return restored(setup)
        }

        override fun manage() {
            manages += 1
        }
    }

    private suspend fun onSubscribeStep(store: StandInStore, setup: StandInSetup = StandInSetup()): HostedSetupModel {
        val wizard = model(setup, surface = playSurface, portal = { HostedPortalSurface.NAME_WEBSITE }, storePurchase = store)
        wizard.load()
        wizard.signInThroughTheBrowser(setup)
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
        return wizard
    }

    @Test
    fun `Play is offered with its price once the product loads, and not before`() = runBlocking {
        val wizard = onSubscribeStep(StandInStore())
        assertTrue(wizard.offersStorePurchase)
        assertEquals("$5.75", wizard.storeOffer?.formattedPrice)

        val missing = onSubscribeStep(StandInStore(offer = null))
        assertFalse(missing.offersStorePurchase)
        assertTrue(missing.storeOfferMissing)
        assertFalse(wizard.storeOfferMissing)
    }

    @Test
    fun `a submitted purchase moves the wizard on with the account's token`() = runBlocking {
        val setup = StandInSetup()
        val store = StandInStore(outcome = { client ->
            StorePurchaseOutcome.Submitted(client.submitPlayPurchase("p", "t"))
        })
        val wizard = onSubscribeStep(store, setup)

        wizard.purchaseInStore()

        assertEquals(listOf("token"), store.tokens)
        assertEquals(HostedScreen.CREATE_VAULT, wizard.screen)
        assertEquals(null, wizard.errorMessage)
    }

    @Test
    fun `a subscription owned by another account says so and stays on the subscribe step`() = runBlocking {
        val store = StandInStore(outcome = { throw HostedException.StoreSubscriptionOwnedElsewhere() })
        val wizard = onSubscribeStep(store)

        wizard.purchaseInStore()

        assertEquals("sync.hosted.errors.storeSubscriptionOwnedElsewhere", wizard.errorMessage?.path)
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
    }

    @Test
    fun `a pending payment is announced and moves nothing`() = runBlocking {
        val shell = StandInShell()
        val setup = StandInSetup()
        val store = StandInStore(outcome = { StorePurchaseOutcome.Pending })
        val wizard = model(setup, shell, surface = playSurface, storePurchase = store)
        wizard.load()
        wizard.signInThroughTheBrowser(setup)

        wizard.purchaseInStore()

        assertEquals(listOf("sync.hosted.subscribe.store.pending"), shell.announcements)
        assertEquals(HostedScreen.SUBSCRIBE, wizard.screen)
    }

    @Test
    fun `I've subscribed hands Play's purchases to the server again before reading the account`() = runBlocking {
        val setup = StandInSetup()
        val store = StandInStore(restored = { client -> client.submitPlayPurchase("p", "t") })
        val wizard = onSubscribeStep(store, setup)

        wizard.checkSubscription()

        assertEquals(1, store.restores)
        assertEquals(HostedScreen.CREATE_VAULT, wizard.screen)
    }

    @Test
    fun `Manage opens Play for a Play subscription, never the web portal`() = runBlocking {
        val setup = unlockedSetup().apply { source = BillingSource.PLAY }
        val store = StandInStore()
        val wizard = model(setup, surface = playSurface, storePurchase = store)
        wizard.load()
        assertTrue(wizard.managesInStore)

        wizard.manageSubscription()

        assertEquals(1, store.manages)
        assertFalse(setup.calls.contains("billingPortal"))
    }
}
