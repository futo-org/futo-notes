package com.futo.notes.sync.hosted

import uniffi.futo_notes_ffi.BillingStatus
import uniffi.futo_notes_ffi.HostedSetupClientInterface

/** How a store purchase ended, as far as the subscribe step needs to know. */
sealed interface StorePurchaseOutcome {
    /** The server bound the purchase to this account and answered its billing. */
    data class Submitted(val status: BillingStatus) : StorePurchaseOutcome

    /**
     * The payment has not cleared (a cash or bank payment, say). Nothing is
     * submitted for it yet; it is once Play reports it purchased.
     */
    data object Pending : StorePurchaseOutcome

    /** The person backed out of Play's sheet. */
    data object Cancelled : StorePurchaseOutcome
}

/**
 * The subscription as the store sells it: the price Play formats for this
 * account. Only a one-month base plan is offered, because that is what the
 * copy beside the button says.
 */
data class HostedStoreOffer(val formattedPrice: String)

/**
 * The Play purchase of the hosted subscription.
 *
 * Rust decides whether this build may sell through Play at all
 * (`hostedPurchaseSurface` over [HostedSyncBuild.distribution], ADR 0014
 * decision 8): only the `play` flavor does, and the `direct` flavor stays free
 * of Play services (ADR 0007), so the one implementation lives in the `play`
 * source set (`PlayHostedPurchase`) and [HostedStoreBilling.purchase] is null
 * on `direct`. It buys with `setObfuscatedAccountId(storeAccountToken)` and
 * hands the purchase token to `setup.submitPlayPurchase`; the server
 * acknowledges it, never the app.
 */
interface HostedStorePurchase {
    /** The product as Play sells it, or null when it does not load. */
    suspend fun loadOffer(): HostedStoreOffer?

    suspend fun purchase(
        setup: HostedSetupClientInterface,
        storeAccountToken: String,
    ): StorePurchaseOutcome

    /**
     * Hands every active Play purchase of the subscription to the server
     * again. Null when this Google account holds none.
     */
    suspend fun restore(setup: HostedSetupClientInterface): BillingStatus?

    /** Play's own subscription screen. */
    fun manage()
}
