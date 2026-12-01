package com.futo.notes.sync.hosted

import uniffi.futo_notes_ffi.BillingStatus
import uniffi.futo_notes_ffi.HostedException
import uniffi.futo_notes_ffi.HostedSetupClientInterface

/** One Play purchase, as the purchase rules need it. */
data class PlayPurchase(
    val productIds: List<String>,
    val purchaseToken: String,
    /** Paid. A pending one (the payment has not cleared) is not submitted. */
    val purchased: Boolean,
)

/** The subscription's base plan as Play sells it to this account. */
class PlayOffer(
    val formattedPrice: String,
    /** What the live port launches the sheet with; opaque to the rules. */
    val details: Any?,
)

/** How Play's purchase sheet ended. */
sealed interface PlayLaunch {
    /** Play's purchases listener answered with these. */
    data class Updated(val purchases: List<PlayPurchase>) : PlayLaunch
    data object Cancelled : PlayLaunch
    /** This Google account already holds the subscription. */
    data object AlreadyOwned : PlayLaunch
    /** Play could not sell it: no Play Store, no network, a billing error. */
    data object Unavailable : PlayLaunch
}

/**
 * Play Billing, as far as the hosted subscription uses it. A port so the
 * rules in [PlayHostedPurchase] run in JVM tests with a fake; the live one
 * is [LivePlayBilling], over `BillingClient`.
 */
interface PlayBillingPort {
    suspend fun offer(productId: String): PlayOffer?
    suspend fun launch(offer: PlayOffer, obfuscatedAccountId: String): PlayLaunch
    /** `queryPurchasesAsync(SUBS)`: what this Google account holds now. */
    suspend fun activePurchases(): List<PlayPurchase>
    fun openSubscriptions(productId: String)
}

/**
 * The hosted subscription bought through Play Billing (plan M5, ADR 0014
 * decision 8).
 *
 * **A paid purchase is never lost, and never acknowledged here.** The server
 * acknowledges a purchase when it accepts its token; Play refunds one nobody
 * acknowledged within three days. So every paid purchase goes to the server:
 * the one the sheet answers with, any Play reports later (a pending one
 * clearing), and on every start everything the account holds
 * ([submitHeld]), which picks up one whose submission a crash or a lost
 * network cut off. The server also hears of each purchase from Play's own
 * notifications, by the `obfuscatedAccountId` set here.
 */
class PlayHostedPurchase(
    private val port: PlayBillingPort,
    private val productId: String,
    private val log: (String) -> Unit,
) : HostedStorePurchase {
    override suspend fun loadOffer(): HostedStoreOffer? =
        port.offer(productId)?.let { HostedStoreOffer(it.formattedPrice) }

    override suspend fun purchase(
        setup: HostedSetupClientInterface,
        storeAccountToken: String,
    ): StorePurchaseOutcome {
        val offer = port.offer(productId) ?: throw HostedException.BillingUnavailable()
        return when (val result = port.launch(offer, storeAccountToken)) {
            is PlayLaunch.Updated -> {
                val ours = result.purchases.filter { productId in it.productIds }
                val paid = ours.firstOrNull { it.purchased }
                when {
                    paid != null -> StorePurchaseOutcome.Submitted(submit(paid, setup))
                    ours.isNotEmpty() -> StorePurchaseOutcome.Pending
                    else -> StorePurchaseOutcome.Cancelled
                }
            }
            PlayLaunch.Cancelled -> StorePurchaseOutcome.Cancelled
            // Held already, on this Google account: hand it over, which
            // also says when it belongs to another FUTO account. Held but
            // not paid yet is a payment still clearing.
            PlayLaunch.AlreadyOwned ->
                restore(setup)?.let { StorePurchaseOutcome.Submitted(it) }
                    ?: StorePurchaseOutcome.Pending
            PlayLaunch.Unavailable -> throw HostedException.BillingUnavailable()
        }
    }

    override suspend fun restore(setup: HostedSetupClientInterface): BillingStatus? {
        var status: BillingStatus? = null
        var refusal: Exception? = null
        for (purchase in held()) {
            try {
                status = submit(purchase, setup)
            } catch (e: HostedException) {
                refusal = refusal ?: e
            }
        }
        status?.let { return it }
        refusal?.let { throw it }
        return null
    }

    override fun manage() = port.openSubscriptions(productId)

    /**
     * On start, and for purchases Play reports outside a sheet: every paid
     * purchase this account holds goes to the server. Nothing is shown;
     * a failure waits for the next start. Answers whether the server took any.
     */
    suspend fun submitHeld(
        setup: HostedSetupClientInterface,
        purchases: List<PlayPurchase>? = null,
    ): Boolean {
        var took = false
        val paid = purchases?.filter { it.purchased && productId in it.productIds } ?: held()
        for (purchase in paid) {
            try {
                submit(purchase, setup)
                took = true
            } catch (e: HostedException) {
                log("Play purchase not submitted, retried on the next start: $e")
            }
        }
        return took
    }

    private suspend fun held(): List<PlayPurchase> =
        port.activePurchases().filter { it.purchased && productId in it.productIds }

    private suspend fun submit(purchase: PlayPurchase, setup: HostedSetupClientInterface): BillingStatus =
        setup.submitPlayPurchase(productId, purchase.purchaseToken)
}
