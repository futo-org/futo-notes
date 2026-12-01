package com.futo.notes.sync.hosted

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import uniffi.futo_notes_ffi.HostedException

/**
 * The Play rules that keep a paid purchase from being lost, over a fake
 * `BillingClient`: the purchase names the account and goes to the server,
 * nothing is acknowledged here, a pending payment submits nothing, and
 * everything the account holds goes to the server again on start and on
 * Restore. `play` flavor only: `direct` has no Play Billing to fake.
 */
class PlayHostedPurchaseTest {
    private val product = "com.futo.notes.sync.monthly"

    /** `BillingClient`, as far as [PlayHostedPurchase] reaches it. */
    private class FakeBilling(
        var offer: PlayOffer? = PlayOffer("$5.75", "details"),
        var launch: PlayLaunch = PlayLaunch.Cancelled,
        var held: List<PlayPurchase> = emptyList(),
    ) : PlayBillingPort {
        val accountIds = mutableListOf<String>()
        var queries = 0
        var opened: String? = null

        override suspend fun offer(productId: String) = offer

        override suspend fun launch(offer: PlayOffer, obfuscatedAccountId: String): PlayLaunch {
            accountIds += obfuscatedAccountId
            return launch
        }

        override suspend fun activePurchases(): List<PlayPurchase> {
            queries += 1
            return held
        }

        override fun openSubscriptions(productId: String) {
            opened = productId
        }
    }

    private fun paid(token: String, productId: String = product) = PlayPurchase(listOf(productId), token, purchased = true)

    private fun pending(token: String) = PlayPurchase(listOf(product), token, purchased = false)

    private fun purchase(billing: FakeBilling) = PlayHostedPurchase(billing, product, log = {})

    @Test
    fun `a purchase names the account and its token goes to the server`() = runBlocking {
        val billing = FakeBilling(launch = PlayLaunch.Updated(listOf(paid("tok-1"))))
        val setup = StandInSetup()

        val outcome = purchase(billing).purchase(setup, "account-token")

        assertEquals(listOf("account-token"), billing.accountIds)
        assertEquals(listOf(product to "tok-1"), setup.submittedPurchases)
        assertTrue(outcome is StorePurchaseOutcome.Submitted)
    }

    @Test
    fun `a refused submission is the error, and the next start hands it over again`() = runBlocking {
        val billing = FakeBilling(launch = PlayLaunch.Updated(listOf(paid("tok-1"))), held = listOf(paid("tok-1")))
        val refusing = StandInSetup().apply { submitFailure = HostedException.StoreSubscriptionOwnedElsewhere() }

        try {
            purchase(billing).purchase(refusing, "account-token")
            fail("the refusal is the error")
        } catch (expected: HostedException.StoreSubscriptionOwnedElsewhere) {
        }

        val accepting = StandInSetup()
        assertTrue(purchase(billing).submitHeld(accepting))
        assertEquals(listOf(product to "tok-1"), accepting.submittedPurchases)
    }

    @Test
    fun `a pending payment submits nothing until Play reports it paid`() = runBlocking {
        val billing = FakeBilling(launch = PlayLaunch.Updated(listOf(pending("tok-1"))))
        val setup = StandInSetup()

        assertEquals(StorePurchaseOutcome.Pending, purchase(billing).purchase(setup, "account-token"))
        assertTrue(setup.submittedPurchases.isEmpty())

        // Play's listener later: the same purchase, paid.
        assertTrue(purchase(billing).submitHeld(setup, listOf(paid("tok-1"))))
        assertEquals(listOf(product to "tok-1"), setup.submittedPurchases)
    }

    @Test
    fun `a cancelled sheet submits nothing, and an unavailable Play is billing_unavailable`() = runBlocking {
        val setup = StandInSetup()
        assertEquals(StorePurchaseOutcome.Cancelled, purchase(FakeBilling()).purchase(setup, "t"))
        try {
            purchase(FakeBilling(launch = PlayLaunch.Unavailable)).purchase(setup, "t")
            fail("Play could not sell it")
        } catch (expected: HostedException.BillingUnavailable) {
        }
        try {
            purchase(FakeBilling(offer = null)).purchase(setup, "t")
            fail("the product did not load")
        } catch (expected: HostedException.BillingUnavailable) {
        }
        assertTrue(setup.submittedPurchases.isEmpty())
    }

    @Test
    fun `a subscription this Google account already holds is handed over instead`() = runBlocking {
        val billing = FakeBilling(launch = PlayLaunch.AlreadyOwned, held = listOf(paid("tok-1")))
        val setup = StandInSetup()

        val outcome = purchase(billing).purchase(setup, "t")

        assertTrue(outcome is StorePurchaseOutcome.Submitted)
        assertEquals(listOf(product to "tok-1"), setup.submittedPurchases)
    }

    @Test
    fun `already owned but not yet paid is a pending payment, and submits nothing`() = runBlocking {
        val billing = FakeBilling(launch = PlayLaunch.AlreadyOwned, held = listOf(pending("tok-1")))
        val setup = StandInSetup()

        assertEquals(StorePurchaseOutcome.Pending, purchase(billing).purchase(setup, "t"))
        assertTrue(setup.submittedPurchases.isEmpty())
    }

    @Test
    fun `restore hands every paid purchase of the subscription to the server, and nothing else`() = runBlocking {
        val billing = FakeBilling(held = listOf(paid("tok-1"), pending("tok-2"), paid("tok-3", "another.product")))
        val setup = StandInSetup()

        val status = purchase(billing).restore(setup)

        assertEquals(listOf(product to "tok-1"), setup.submittedPurchases)
        assertTrue(status!!.entitled)
    }

    @Test
    fun `restore with nothing held answers null, and a refusal is the error`() = runBlocking {
        assertNull(purchase(FakeBilling()).restore(StandInSetup()))

        val refusing = StandInSetup().apply { submitFailure = HostedException.StoreSubscriptionOwnedElsewhere() }
        try {
            purchase(FakeBilling(held = listOf(paid("tok-1")))).restore(refusing)
            fail("the refusal is the error")
        } catch (expected: HostedException.StoreSubscriptionOwnedElsewhere) {
        }
    }

    @Test
    fun `the start-of-app restore shows nothing and says whether the server took any`() = runBlocking {
        val refusing = StandInSetup().apply { submitFailure = HostedException.Network("offline") }
        val billing = FakeBilling(held = listOf(paid("tok-1")))

        assertFalse(purchase(billing).submitHeld(refusing))
        assertEquals(1, billing.queries)
        assertFalse(purchase(FakeBilling()).submitHeld(StandInSetup()))
    }

    @Test
    fun `the offer is Play's price, and Manage opens Play at the subscription`() = runBlocking {
        val billing = FakeBilling()
        assertEquals(HostedStoreOffer("$5.75"), purchase(billing).loadOffer())
        assertNull(purchase(FakeBilling(offer = null)).loadOffer())
        purchase(billing).manage()
        assertEquals(product, billing.opened)
    }
}
