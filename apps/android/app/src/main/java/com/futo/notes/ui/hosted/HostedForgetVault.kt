package com.futo.notes.ui.hosted

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.sync.hosted.HostedSetupModel
import com.futo.notes.sync.hosted.forgetVault
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * "Forget this vault", for a device that still holds a vault but is no longer
 * signed in — one revoked from elsewhere keeps its key, which pins it to that
 * account. Asks first; the notes stay. Its confirmation's own ConfirmDialog or
 * DismissDialog answers the verb.
 */
@Composable
internal fun ForgetVaultRow(model: HostedSetupModel, scope: CoroutineScope) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    var confirming by rememberSaveable { mutableStateOf(false) }

    PuppetVerbScope {
        if (confirming) {
            listOf(
                PuppetVerb(
                    "ConfirmDialog",
                    controls = listOf("sync.hosted.signIn.forgetVault.confirmAction"),
                ) {
                    confirming = false
                    model.forgetVault()
                },
                PuppetVerb("DismissDialog", controls = listOf("common.actions.cancel")) {
                    confirming = false
                },
            )
        } else if (!model.signingIn) {
            listOf(
                PuppetVerb(
                    "ForgetVault",
                    optional = listOf("answer"),
                    controls = listOf("sync.hosted.signIn.forgetVault.button"),
                ) {
                    refuseWhileBusy(model.busy)
                    confirming = true
                },
            )
        } else {
            emptyList()
        }
    }

    Text(
        localization.localizedText("sync.hosted.signIn.forgetVault.body"),
        style = FutoType.small,
        color = c.textSecondary,
    )
    OutlinedButton(
        enabled = !model.busy,
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = { confirming = true },
    ) {
        Text(localization.localizedText("sync.hosted.signIn.forgetVault.button"), color = c.danger)
    }

    if (confirming) {
        AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text(localization.localizedText("sync.hosted.signIn.forgetVault.confirmationTitle")) },
            text = { Text(localization.localizedText("sync.hosted.signIn.forgetVault.confirmationBody")) },
            confirmButton = {
                TextButton(onClick = {
                    confirming = false
                    scope.launch { model.forgetVault() }
                }) {
                    Text(
                        localization.localizedText("sync.hosted.signIn.forgetVault.confirmAction"),
                        color = c.danger,
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { confirming = false }) {
                    Text(localization.localizedText("common.actions.cancel"))
                }
            },
        )
    }
}
