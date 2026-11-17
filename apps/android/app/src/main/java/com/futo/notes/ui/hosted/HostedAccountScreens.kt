package com.futo.notes.ui.hosted

import com.futo.notes.sync.hosted.signOut
import com.futo.notes.sync.hosted.chooseRegion
import com.futo.notes.sync.hosted.cancelRegion
import com.futo.notes.sync.hosted.confirmRegion
import com.futo.notes.sync.hosted.restoreAccount
import com.futo.notes.sync.hosted.revokeDevice
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.sync.hosted.HostedSetupModel
import com.futo.notes.sync.hosted.backToAccount
import com.futo.notes.sync.hosted.timestampMillis
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * The region step. Each region is a row; choosing one asks first, because the
 * choice is permanent (ADR 0014, decision 4).
 */
@Composable
fun ColumnScope.RegionStep(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current

    PuppetVerbScope {
        if (model.proposedRegion != null) {
            listOf(
                PuppetVerb("ConfirmDialog", controls = listOf("sync.hosted.region.confirm.action")) {
                    model.confirmRegion()
                },
                PuppetVerb("DismissDialog", controls = listOf("common.actions.cancel")) {
                    model.cancelRegion()
                },
            )
        } else {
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
                    mapOf("confirming" to region.id)
                },
            )
        }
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
                model.chooseRegion(region)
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

    model.proposedRegion?.let { region ->
        AlertDialog(
            onDismissRequest = { model.cancelRegion() },
            title = {
                Text(
                    localization.localizedText(
                        "sync.hosted.region.confirm.title",
                        mapOf("region" to region.name),
                    ),
                )
            },
            text = { Text(localization.localizedText("sync.hosted.region.confirm.body")) },
            confirmButton = {
                TextButton(onClick = { scope.launch { model.confirmRegion() } }) {
                    Text(localization.localizedText("sync.hosted.region.confirm.action"))
                }
            },
            dismissButton = {
                TextButton(onClick = { model.cancelRegion() }) {
                    Text(localization.localizedText("common.actions.cancel"))
                }
            },
        )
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

/**
 * Every device signed in to this account. Signing this device out here is the
 * same as Sign out (ADR 0014, decision 10).
 */
@Composable
fun ColumnScope.DevicesStep(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current

    PuppetVerbScope {
        listOf(
            PuppetVerb("RevokeDevice", required = listOf("device"), controls = listOf("sync.hosted.devices.revoke.action")) { args ->
                refuseWhileBusy(model.busy)
                // A session id, or a device name when exactly one device has it.
                val wanted = args.optString("device")
                val named = model.devices.filter { it.deviceName == wanted }
                val match = model.devices.firstOrNull { it.id == wanted } ?: named.singleOrNull()
                    ?: throw PuppetVerbRefusal(
                        404,
                        "no one device \"$wanted\"; signed in: " + model.devices.joinToString("; ") {
                            "${it.id} (${it.deviceName ?: it.userAgent}${if (it.current) ", this device" else ""})"
                        },
                    )
                model.revokeDevice(match.id)
                mapOf("screen" to model.screen.name, "devices" to model.devices.map { it.id })
            },
            PuppetVerb("CloseDevices", controls = listOf("sync.hosted.devices.done")) {
                model.backToAccount()
            },
        )
    }

    HostedStepHeader("sync.hosted.devices.title", "sync.hosted.devices.body")
    model.devices.forEach { device ->
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.weight(1f)) {
                Text(device.deviceName ?: device.userAgent, style = FutoType.body, color = c.textPrimary)
                val lastUsed = timestampMillis(device.lastUsedAt)
                if (device.current) {
                    Text(
                        localization.localizedText("sync.hosted.devices.thisDevice"),
                        style = FutoType.small,
                        color = c.textSecondary,
                    )
                } else if (lastUsed != null) {
                    Text(
                        localization.localizedText(
                            "sync.hosted.devices.lastUsed",
                            mapOf("when" to localization.localizedRelativeTime(lastUsed)),
                        ),
                        style = FutoType.small,
                        color = c.textSecondary,
                    )
                }
            }
            TextButton(
                enabled = !model.busy,
                onClick = { scope.launch { model.revokeDevice(device.id) } },
            ) {
                Text(localization.localizedText("sync.hosted.devices.revoke.action"), color = c.danger)
            }
        }
    }
    OutlinedButton(
        enabled = !model.busy,
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = { scope.launch { model.backToAccount() } },
    ) {
        Text(localization.localizedText("sync.hosted.devices.done"), color = c.textSecondary)
    }
}
