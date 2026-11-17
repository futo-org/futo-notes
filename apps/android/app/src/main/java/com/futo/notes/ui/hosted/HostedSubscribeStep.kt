package com.futo.notes.ui.hosted

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.sync.hosted.HostedSetupModel
import com.futo.notes.sync.hosted.checkSubscription
import com.futo.notes.sync.hosted.offersStorePurchase
import com.futo.notes.sync.hosted.purchaseInStore
import com.futo.notes.sync.hosted.purchaseSurface
import com.futo.notes.sync.hosted.storeOfferMissing
import com.futo.notes.sync.hosted.subscribe
import com.futo.notes.sync.hosted.managesInStore
import com.futo.notes.sync.hosted.mayOpenPortal
import com.futo.notes.sync.hosted.websiteName
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * The subscribe step, offering only what Rust's purchase rule allows this
 * build: the web checkout (`direct`), Play's purchase with its price and
 * renewal terms beside it (`play`), and the website named in plain text only
 * on a `play` build whose deployment has no Play rail (ADR 0005, 0007).
 */
@Composable
fun ColumnScope.SubscribeStep(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val linksOut = model.purchaseSurface?.webCheckout == true
    // Checkout waits on a browser for minutes and the listener answers one verb
    // at a time, so Subscribe starts the wait and answers, leaving Cancel reachable.
    PuppetVerbScope {
        buildList {
            if (linksOut) {
                add(
                    PuppetVerb("Subscribe", controls = listOf("sync.hosted.subscribe.button")) {
                        refuseWhileBusy(model.busy)
                        scope.launch { model.subscribe() }
                        mapOf("started" to true)
                    },
                )
            }
            add(
                PuppetVerb("CheckSubscription", controls = listOf("sync.hosted.subscribe.checkAgain")) {
                    refuseWhileBusy(model.busy)
                    model.checkSubscription()
                },
            )
        }
    }
    HostedStepHeader(
        "sync.hosted.subscribe.title",
        if (linksOut) "sync.hosted.subscribe.body" else "sync.hosted.subscribe.store.body",
    )
    when {
        model.offersStorePurchase -> StoreOffer(model, scope)
        linksOut -> Button(
            enabled = !model.busy,
            colors = ButtonDefaults.buttonColors(
                containerColor = c.accent,
                contentColor = Color.White,
            ),
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { scope.launch { model.subscribe() } },
        ) { Text(localization.localizedText("sync.hosted.subscribe.button")) }
        model.purchaseSurface?.nameWebsite == true -> WebsiteLine(model)
    }
    if (model.storeOfferMissing) {
        Text(
            localization.localizedText("sync.hosted.errors.billingUnavailable"),
            style = FutoType.small,
            color = c.textSecondary,
        )
    }
    TextButton(
        enabled = !model.busy,
        onClick = { scope.launch { model.checkSubscription() } },
    ) { Text(localization.localizedText("sync.hosted.subscribe.checkAgain"), color = c.textAccent) }
}

/**
 * Play's purchase, wherever the subscription is sold: the button, the price
 * and period as Play formats them, and how it renews and is cancelled. The
 * server acknowledges the purchase; Play's sheet is OS UI, so the verb starts
 * it and answers.
 */
@Composable
private fun ColumnScope.StoreOffer(model: HostedSetupModel, scope: CoroutineScope) {
    val offer = model.storeOffer ?: return
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    PuppetVerbScope {
        listOf(
            PuppetVerb("SubscribeInStore", controls = listOf("sync.hosted.subscribe.store.playButton")) {
                refuseWhileBusy(model.busy)
                scope.launch { model.purchaseInStore() }
                mapOf("started" to true)
            },
        )
    }
    Button(
        enabled = !model.busy,
        colors = ButtonDefaults.buttonColors(
            containerColor = c.accent,
            contentColor = Color.White,
        ),
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = { scope.launch { model.purchaseInStore() } },
    ) { Text(localization.localizedText("sync.hosted.subscribe.store.playButton")) }
    Text(
        localization.localizedText("sync.hosted.subscribe.store.price", mapOf("price" to offer.formattedPrice)),
        style = FutoType.body,
        color = c.textPrimary,
    )
    Text(
        localization.localizedText("sync.hosted.subscribe.store.termsPlay"),
        style = FutoType.small,
        color = c.textSecondary,
    )
}

/** The website named in plain text, for a build that may not link to it. */
@Composable
private fun WebsiteLine(model: HostedSetupModel) {
    Text(
        LocalLocalization.current.localizedText(
            "sync.hosted.subscribe.website",
            mapOf("site" to model.websiteName),
        ),
        style = FutoType.small,
        color = FutoTheme.colors.textSecondary,
    )
}

/**
 * Sync paused: the last write was refused (402) or the account is not
 * entitled. A lapsed account with a vault reads and unlocks first, and this is
 * where it is offered Subscribe (ADR 0014, decision 3): Play's purchase on
 * `play`, the web checkout where this build may link to it, and the website
 * named only where Rust's rule says so.
 */
@Composable
internal fun ColumnScope.SyncPausedBanner(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val linksOut = model.purchaseSurface?.webCheckout == true && !model.offersStorePurchase
    PuppetVerbScope {
        if (linksOut) {
            listOf(
                PuppetVerb("Subscribe", controls = listOf("sync.hosted.banner.syncPaused.action")) {
                    refuseWhileBusy(model.busy)
                    scope.launch { model.subscribe() }
                    mapOf("started" to true)
                },
            )
        } else {
            emptyList()
        }
    }
    Surface(
        color = c.surfaceSunken,
        shape = RoundedCornerShape(FutoRadius.md),
        border = BorderStroke(1.dp, c.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                localization.localizedText("sync.hosted.banner.syncPaused.title"),
                style = FutoType.title,
                color = c.textPrimary,
            )
            Text(
                localization.localizedText("sync.hosted.banner.syncPaused.body"),
                style = FutoType.small,
                color = c.textSecondary,
            )
            when {
                model.offersStorePurchase -> StoreOffer(model, scope)
                linksOut -> OutlinedButton(
                    enabled = !model.busy,
                    shape = RoundedCornerShape(FutoRadius.md),
                    onClick = { scope.launch { model.subscribe() } },
                ) {
                    Text(localization.localizedText("sync.hosted.banner.syncPaused.action"), color = c.textAccent)
                }
                model.purchaseSurface?.nameWebsite == true -> WebsiteLine(model)
            }
        }
    }
}

/** What the card says about managing a subscription it may not link to. */
internal fun manageLine(
    model: com.futo.notes.sync.hosted.HostedSetupModel,
    localization: com.futo.notes.localization.Localization,
): String? {
    val billing = model.billing ?: return null
    if (model.mayOpenPortal || model.managesInStore) return null
    return when (billing.source) {
        uniffi.futo_notes_ffi.BillingSource.WEB -> localization.localizedText(
            "sync.hosted.account.manageOnWebsite",
            mapOf("site" to model.websiteName),
        )
        uniffi.futo_notes_ffi.BillingSource.APP_STORE ->
            localization.localizedText("sync.hosted.account.managedInAppStore")
        uniffi.futo_notes_ffi.BillingSource.PLAY ->
            localization.localizedText("sync.hosted.account.managedInPlay")
        null -> null
    }
}
