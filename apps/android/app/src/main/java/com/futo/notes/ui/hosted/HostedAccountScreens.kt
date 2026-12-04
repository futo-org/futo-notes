package com.futo.notes.ui.hosted

import com.futo.notes.sync.hosted.signOut
import com.futo.notes.sync.hosted.chooseRegion
import com.futo.notes.sync.hosted.restoreAccount
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.sync.hosted.HostedSetupModel
import com.futo.notes.sync.hosted.timestampMillis
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * The region step. Each region is a row; tapping one chooses it, for good
 * (ADR 0014, decision 4), which the step's caption says.
 */
@Composable
fun ColumnScope.RegionStep(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current

    PuppetVerbScope {
        listOf(
            PuppetVerb("ChooseRegion", required = listOf("regionId")) { args ->
                refuseWhileBusy(model.busy)
                val id = args.optString("regionId")
                val region = model.regions.firstOrNull { it.id == id }
                    ?: throw PuppetVerbRefusal(
                        404,
                        "no region \"$id\"; this server offers: " +
                            model.regions.joinToString(", ") { it.id },
                    )
                model.chooseRegion(region)
                mapOf("chose" to region.id)
            },
        )
    }

    HostedStepHeader("sync.hosted.region.title", "sync.hosted.region.body")
    Text(
        localization.localizedText("sync.hosted.region.permanent"),
        style = FutoType.small,
        color = c.danger,
    )
    model.regions.forEach { region ->
        Surface(
            color = c.surface,
            shape = RoundedCornerShape(FutoRadius.md),
            border = BorderStroke(1.dp, c.border),
            modifier = Modifier.fillMaxWidth().clickable(enabled = !model.busy) {
                scope.launch { model.chooseRegion(region) }
            },
        ) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
                Text(region.name, style = FutoType.body, color = c.textPrimary)
                if (region.description.isNotEmpty()) {
                    Text(region.description, style = FutoType.small, color = c.textSecondary)
                }
            }
        }
    }
}

/**
 * An account scheduled for deletion: sync is stopped, and Restore undoes it
 * until `purge_at`. Sign out stays, so a person can leave it to lapse.
 */
@Composable
fun ColumnScope.PendingDeletionStep(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current

    PuppetVerbScope {
        listOf(
            PuppetVerb("RestoreAccount", controls = listOf("sync.hosted.pendingDeletion.restore")) {
                refuseWhileBusy(model.busy)
                model.restoreAccount()
            },
            PuppetVerb("SignOutOfFuto", controls = listOf("sync.hosted.account.signOut")) {
                refuseWhileBusy(model.busy)
                model.signOut()
            },
        )
    }

    Text(
        localization.localizedText("sync.hosted.pendingDeletion.title"),
        style = FutoType.title,
        color = c.textPrimary,
    )
    Text(model.email, style = FutoType.body, color = c.textPrimary)
    val millis = model.purgeAt?.let(::timestampMillis)
    Text(
        if (millis != null) {
            localization.localizedText(
                "sync.hosted.pendingDeletion.body",
                mapOf("date" to localization.localizedAbsoluteDate(millis)),
            )
        } else {
            localization.localizedText("sync.hosted.pendingDeletion.bodyNoDate")
        },
        style = FutoType.small,
        color = c.textSecondary,
    )
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        OutlinedButton(
            enabled = !model.busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { scope.launch { model.restoreAccount() } },
        ) {
            Text(localization.localizedText("sync.hosted.pendingDeletion.restore"), color = c.textAccent)
        }
        OutlinedButton(
            enabled = !model.busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { scope.launch { model.signOut() } },
        ) {
            Text(localization.localizedText("sync.hosted.account.signOut"), color = c.danger)
        }
    }
}
