package com.futo.notes.sync.hosted

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import com.android.billingclient.api.BillingClient
import com.android.billingclient.api.BillingClient.BillingResponseCode
import com.android.billingclient.api.BillingClient.ProductType
import com.android.billingclient.api.BillingClientStateListener
import com.android.billingclient.api.BillingFlowParams
import com.android.billingclient.api.BillingResult
import com.android.billingclient.api.PendingPurchasesParams
import com.android.billingclient.api.ProductDetails
import com.android.billingclient.api.Purchase
import com.android.billingclient.api.PurchasesUpdatedListener
import com.android.billingclient.api.QueryProductDetailsParams
import com.android.billingclient.api.QueryPurchasesParams
import kotlin.coroutines.resume
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Play Billing for the hosted subscription, and nothing else: no decision
 * about what a purchase means is made here, and nothing is acknowledged —
 * the server does that when it accepts the token.
 *
 * [unsolicited] gets the purchases Play reports outside a sheet this object
 * opened: a pending payment clearing, a purchase made while another screen
 * was up.
 */
class LivePlayBilling(
    context: Context,
    private val activity: () -> Activity?,
    private val unsolicited: (List<PlayPurchase>) -> Unit,
) : PlayBillingPort {
    private val context = context.applicationContext
    private var sheet: CompletableDeferred<PlayLaunch>? = null
    private val connecting = Mutex()

    private val listener = PurchasesUpdatedListener { result, purchases ->
        val answer = launchOutcome(result.responseCode, purchases)
        val waiting = sheet
        if (waiting != null && !waiting.isCompleted) {
            sheet = null
            waiting.complete(answer)
        } else if (answer is PlayLaunch.Updated) {
            unsolicited(answer.purchases)
        }
    }

    private val client: BillingClient = BillingClient.newBuilder(this.context)
        .setListener(listener)
        // Required since PBL 7; a subscription's first payment can be pending
        // too, which `PlayPurchase.purchased` carries.
        .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
        .enableAutoServiceReconnection()
        .build()

    override suspend fun offer(productId: String): PlayOffer? {
        if (!connected()) return null
        val params = QueryProductDetailsParams.newBuilder()
            .setProductList(
                listOf(
                    QueryProductDetailsParams.Product.newBuilder()
                        .setProductId(productId)
                        .setProductType(ProductType.SUBS)
                        .build(),
                ),
            )
            .build()
        val details: ProductDetails = suspendCancellableCoroutine { done ->
            client.queryProductDetailsAsync(params) { result, found ->
                done.resume(
                    found.productDetailsList.firstOrNull()
                        .takeIf { result.responseCode == BillingResponseCode.OK },
                )
            }
        } ?: return null
        // The base plan, not a promotional offer on it, billed every month.
        val plan = details.subscriptionOfferDetails?.firstOrNull { it.offerId == null } ?: return null
        val phase = plan.pricingPhases.pricingPhaseList.singleOrNull() ?: return null
        if (phase.billingPeriod != "P1M") return null
        return PlayOffer(phase.formattedPrice, details to plan.offerToken)
    }

    override suspend fun launch(offer: PlayOffer, obfuscatedAccountId: String): PlayLaunch {
        val on = activity() ?: return PlayLaunch.Unavailable
        @Suppress("UNCHECKED_CAST")
        val (details, offerToken) = offer.details as Pair<ProductDetails, String>
        val params = BillingFlowParams.newBuilder()
            .setProductDetailsParamsList(
                listOf(
                    BillingFlowParams.ProductDetailsParams.newBuilder()
                        .setProductDetails(details)
                        .setOfferToken(offerToken)
                        .build(),
                ),
            )
            .setObfuscatedAccountId(obfuscatedAccountId)
            .build()
        val waiting = CompletableDeferred<PlayLaunch>()
        sheet = waiting
        try {
            val launched = client.launchBillingFlow(on, params)
            if (launched.responseCode != BillingResponseCode.OK) {
                return launchOutcome(launched.responseCode, null)
            }
            return waiting.await()
        } finally {
            // A screen that went away under the sheet must not leave a dead
            // waiter that swallows the next purchase Play reports: that one
            // goes to `unsolicited` and on to the server.
            if (sheet === waiting) sheet = null
        }
    }

    override suspend fun activePurchases(): List<PlayPurchase> {
        if (!connected()) return emptyList()
        val params = QueryPurchasesParams.newBuilder().setProductType(ProductType.SUBS).build()
        return suspendCancellableCoroutine { done ->
            client.queryPurchasesAsync(params) { result, purchases ->
                done.resume(
                    if (result.responseCode == BillingResponseCode.OK) purchases.map(::playPurchase) else emptyList(),
                )
            }
        }
    }

    /** Play's subscriptions screen, at this subscription. */
    override fun openSubscriptions(productId: String) {
        val uri = Uri.parse("https://play.google.com/store/account/subscriptions")
            .buildUpon()
            .appendQueryParameter("sku", productId)
            .appendQueryParameter("package", context.packageName)
            .build()
        val on = activity()
        val intent = Intent(Intent.ACTION_VIEW, uri)
        if (on != null) on.startActivity(intent) else context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /**
     * One connection attempt at a time: a second `startConnection` while the
     * first is still connecting is refused, which would make that caller's
     * query come back empty.
     */
    private suspend fun connected(): Boolean = connecting.withLock {
        if (client.isReady) return@withLock true
        suspendCancellableCoroutine { done ->
            client.startConnection(object : BillingClientStateListener {
                override fun onBillingSetupFinished(result: BillingResult) {
                    if (done.isActive) done.resume(result.responseCode == BillingResponseCode.OK)
                }

                override fun onBillingServiceDisconnected() {
                    if (done.isActive) done.resume(false)
                }
            })
        }
    }

    private fun launchOutcome(code: Int, purchases: List<Purchase>?): PlayLaunch = when (code) {
        BillingResponseCode.OK -> PlayLaunch.Updated(purchases.orEmpty().map(::playPurchase))
        BillingResponseCode.USER_CANCELED -> PlayLaunch.Cancelled
        BillingResponseCode.ITEM_ALREADY_OWNED -> PlayLaunch.AlreadyOwned
        else -> PlayLaunch.Unavailable
    }

    private fun playPurchase(purchase: Purchase) = PlayPurchase(
        productIds = purchase.products,
        purchaseToken = purchase.purchaseToken,
        purchased = purchase.purchaseState == Purchase.PurchaseState.PURCHASED,
    )
}
