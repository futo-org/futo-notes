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
import com.futo.notes.sync.hosted.subscribe
import com.futo.notes.sync.hosted.mayOpenPortal
import com.futo.notes.sync.hosted.websiteName
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * The subscribe step, offering only what Rust's purchase rule allows this
 * build: the web checkout (`direct`), the store sheet once M5 supplies one
 * (`play`), and otherwise the website named in plain text (ADR 0005, 0007).
 */
@Composable
fun ColumnScope.SubscribeStep(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    // Checkout waits on a browser for minutes and the listener answers one verb
    // at a time, so Subscribe starts the wait and answers, leaving Cancel reachable.
    PuppetVerbScope {
        buildList {
            if (model.purchaseSurface?.webCheckout == true) {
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
    HostedStepHeader("sync.hosted.subscribe.title", "sync.hosted.subscribe.body")
    if (model.purchaseSurface?.webCheckout == true) {
        Button(
            enabled = !model.busy,
            colors = ButtonDefaults.buttonColors(
                containerColor = c.accent,
                contentColor = Color.White,
            ),
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { scope.launch { model.subscribe() } },
        ) { Text(localization.localizedText("sync.hosted.subscribe.button")) }
    }
    // M5: the Play button goes here, behind `offersStorePurchase`.
    if (model.offersStorePurchase) {
        Button(
            enabled = !model.busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { scope.launch { model.purchaseInStore() } },
        ) { Text(localization.localizedText("sync.hosted.subscribe.button")) }
    }
    if (model.purchaseSurface?.webCheckout != true && !model.offersStorePurchase) {
        Text(
            localization.localizedText(
                "sync.hosted.subscribe.website",
                mapOf("site" to model.websiteName),
            ),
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
 * Sync paused: the last write was refused (402) or the account is not
 * entitled. A lapsed account with a vault reads and unlocks first, and this is
 * where it is offered Subscribe (ADR 0014, decision 3) — as a link only where
 * this build may link to the web, otherwise naming the website.
 */
@Composable
internal fun ColumnScope.SyncPausedBanner(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val linksOut = model.purchaseSurface?.webCheckout == true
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
            if (linksOut) {
                OutlinedButton(
                    enabled = !model.busy,
                    shape = RoundedCornerShape(FutoRadius.md),
                    onClick = { scope.launch { model.subscribe() } },
                ) {
                    Text(localization.localizedText("sync.hosted.banner.syncPaused.action"), color = c.textAccent)
                }
            } else {
                Text(
                    localization.localizedText(
                        "sync.hosted.subscribe.website",
                        mapOf("site" to model.websiteName),
                    ),
                    style = FutoType.small,
                    color = c.textSecondary,
                )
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
    if (model.mayOpenPortal) return null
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
