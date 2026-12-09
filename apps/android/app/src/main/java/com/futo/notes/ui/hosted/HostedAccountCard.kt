package com.futo.notes.ui.hosted

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.sync.hosted.subscriptionSourceMessage
import com.futo.notes.sync.hosted.subscriptionStateMessage
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.launch
import uniffi.futo_notes_ffi.BillingStatus

/**
 * What a signed-in device shows: who is signed in, where the notes are stored,
 * the subscription in words, the payment provider's portal where this build may
 * link to it, pairing and Devices & access, Delete account, and Sign out.
 *
 * The app writes no billing state — cancellation, invoices, and cards live
 * behind the portal (ADR 0003, decision 8).
 */
@Composable
fun ColumnScope.HostedAccountCard(
    email: String,
    regionName: String?,
    billing: BillingStatus?,
    /** Said instead of a portal button when this build may not link to it. */
    manageLine: String?,
    /**
     * What this vault's sync session is doing, in words the sync screen already
     * uses. Shown here because the end of the wizard is a running sync: a card
     * that reported only the account would leave a person with no sign anything
     * had started.
     */
    syncStatus: String,
    busy: Boolean,
    /** Null where the portal may not be linked to (ADR 0005, 0007, 0014). */
    onManage: (suspend () -> Unit)?,
    /** The FUTO account's own page, in the sign-in browser. */
    onManageAccount: suspend () -> Unit,
    onNewRecoveryKey: suspend () -> Unit,
    onScanAnotherDevice: () -> Unit,
    /** False on a hosted server from before pairing: no pair row, no invites. */
    pairingAvailable: Boolean,
    onOpenPair: () -> Unit,
    onOpenAccess: () -> Unit,
    onDeleteAccount: suspend () -> Unit,
    onSignOut: suspend () -> Unit,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val scope = rememberCoroutineScope()
    var confirmingSignOut by remember { mutableStateOf(false) }
    var confirmingDelete by remember { mutableStateOf(false) }
    var confirmingNewKey by remember { mutableStateOf(false) }

    // Sign out asks first: the confirmation's own ConfirmDialog or DismissDialog answers it.
    PuppetVerbScope {
        if (confirmingNewKey) {
            listOf(
                PuppetVerb(
                    "ConfirmDialog",
                    controls = listOf("sync.hosted.account.newRecoveryKeyConfirmation.confirmAction"),
                ) {
                    confirmingNewKey = false
                    onNewRecoveryKey()
                },
                PuppetVerb("DismissDialog", controls = listOf("common.actions.cancel")) {
                    confirmingNewKey = false
                },
            )
        } else if (confirmingDelete) {
            listOf(
                PuppetVerb("ConfirmDialog", controls = listOf("sync.hosted.account.delete.confirmAction")) {
                    confirmingDelete = false
                    onDeleteAccount()
                },
                PuppetVerb("DismissDialog", controls = listOf("common.actions.cancel")) {
                    confirmingDelete = false
                },
            )
        } else if (confirmingSignOut) {
            listOf(
                PuppetVerb("ConfirmDialog", controls = listOf("sync.hosted.account.signOut")) {
                    confirmingSignOut = false
                    onSignOut()
                },
                PuppetVerb("DismissDialog", controls = listOf("common.actions.cancel")) {
                    confirmingSignOut = false
                },
            )
        } else {
            listOfNotNull(
                onManage?.let { manage ->
                    PuppetVerb("ManageSubscription", controls = listOf("sync.hosted.account.manageSubscription")) {
                        refuseWhileBusy(busy)
                        manage()
                    }
                },
                PuppetVerb("ManageFutoAccount", controls = listOf("sync.hosted.account.manageAccount")) {
                    refuseWhileBusy(busy)
                    onManageAccount()
                },
                PuppetVerb("ReplaceRecoveryKey", controls = listOf("sync.hosted.account.newRecoveryKey")) {
                    refuseWhileBusy(busy)
                    confirmingNewKey = true
                },
                PuppetVerb("OpenScanner", controls = listOf("sync.hosted.pairing.scan.action")) {
                    refuseWhileBusy(busy)
                    onScanAnotherDevice()
                },
                if (pairingAvailable) {
                    PuppetVerb("OpenPairing", controls = listOf("sync.pairing.open")) {
                        refuseWhileBusy(busy)
                        onOpenPair()
                    }
                } else {
                    null
                },
                PuppetVerb("OpenDevicesAccess", controls = listOf("sync.access.title")) {
                    refuseWhileBusy(busy)
                    onOpenAccess()
                },
                PuppetVerb("DeleteAccount", controls = listOf("sync.hosted.account.delete.button")) {
                    refuseWhileBusy(busy)
                    confirmingDelete = true
                },
                PuppetVerb(
                    "SignOutOfFuto",
                    optional = listOf("answer"),
                    controls = listOf("sync.hosted.account.signOut"),
                ) {
                    refuseWhileBusy(busy)
                    confirmingSignOut = true
                },
            )
        }
    }

    Text(
        localization.localizedText("sync.hosted.account.heading"),
        style = FutoType.title,
        color = c.textPrimary,
    )
    Text(email, style = FutoType.body, color = c.textPrimary)
    if (regionName != null) {
        Text(
            localization.localizedText("sync.hosted.account.region", mapOf("region" to regionName)),
            style = FutoType.small,
            color = c.textSecondary,
        )
    }

    if (billing != null) {
        val state = subscriptionStateMessage(billing, localization::localizedRelativeTime)
        Text(
            localization.localizedText(state.path, state.arguments),
            style = FutoType.body,
            color = c.textSecondary,
        )
        // Where it was bought, which is also where it is managed.
        subscriptionSourceMessage(billing.source)?.let { source ->
            Text(
                localization.localizedText(source.path, source.arguments),
                style = FutoType.small,
                color = c.textSecondary,
            )
        }
    }

    Text(syncStatus, style = FutoType.small, color = c.textSecondary)

    OutlinedButton(
        enabled = !busy,
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = { scope.launch { onManageAccount() } },
    ) {
        Text(
            localization.localizedText("sync.hosted.account.manageAccount"),
            color = c.textSecondary,
        )
    }

    // Asks for no current secret: this device already holds the vault key. The
    // key is never shown again once saved, so replacing it is the only offer.
    OutlinedButton(
        enabled = !busy,
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = { confirmingNewKey = true },
    ) {
        Text(
            localization.localizedText("sync.hosted.account.newRecoveryKey"),
            color = c.textSecondary,
        )
    }

    // This device holds the vault key, so it is the one that can hand it to a
    // new device: phones scan, laptops show (ADR 0003, decision 5).
    OutlinedButton(
        enabled = !busy,
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = onScanAnotherDevice,
    ) {
        Text(
            localization.localizedText("sync.hosted.pairing.scan.action"),
            color = c.textSecondary,
        )
    }

    if (onManage != null) {
        OutlinedButton(
            enabled = !busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { scope.launch { onManage() } },
        ) {
            Text(
                localization.localizedText("sync.hosted.account.manageSubscription"),
                color = c.textSecondary,
            )
        }
    } else if (manageLine != null) {
        Text(manageLine, style = FutoType.small, color = c.textSecondary)
    }

    if (pairingAvailable) {
        OutlinedButton(
            enabled = !busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = onOpenPair,
        ) {
            Text(localization.localizedText("sync.pairing.open"), color = c.textSecondary)
        }
    }
    OutlinedButton(
        enabled = !busy,
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = onOpenAccess,
    ) {
        Text(localization.localizedText("sync.access.title"), color = c.textSecondary)
    }

    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        OutlinedButton(
            enabled = !busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { confirmingSignOut = true },
        ) {
            Text(localization.localizedText("sync.hosted.account.signOut"), color = c.danger)
        }
        OutlinedButton(
            enabled = !busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = { confirmingDelete = true },
        ) {
            Text(localization.localizedText("sync.hosted.account.delete.button"), color = c.danger)
        }
    }

    if (confirmingNewKey) {
        AlertDialog(
            onDismissRequest = { confirmingNewKey = false },
            title = {
                Text(localization.localizedText("sync.hosted.account.newRecoveryKeyConfirmation.title"))
            },
            text = {
                Text(localization.localizedText("sync.hosted.account.newRecoveryKeyConfirmation.body"))
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmingNewKey = false
                    scope.launch { onNewRecoveryKey() }
                }) {
                    Text(
                        localization.localizedText(
                            "sync.hosted.account.newRecoveryKeyConfirmation.confirmAction",
                        ),
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmingNewKey = false }) {
                    Text(localization.localizedText("common.actions.cancel"))
                }
            },
        )
    }

    if (confirmingDelete) {
        AlertDialog(
            onDismissRequest = { confirmingDelete = false },
            title = { Text(localization.localizedText("sync.hosted.account.delete.confirmationTitle")) },
            text = { Text(localization.localizedText("sync.hosted.account.delete.confirmationBody")) },
            confirmButton = {
                TextButton(onClick = {
                    confirmingDelete = false
                    scope.launch { onDeleteAccount() }
                }) {
                    Text(localization.localizedText("sync.hosted.account.delete.confirmAction"), color = c.danger)
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmingDelete = false }) {
                    Text(localization.localizedText("common.actions.cancel"))
                }
            },
        )
    }

    if (confirmingSignOut) {
        AlertDialog(
            onDismissRequest = { confirmingSignOut = false },
            title = { Text(localization.localizedText("sync.hosted.signOut.confirmationTitle")) },
            text = {
                Text(localization.localizedText("sync.hosted.signOut.android.confirmationBody"))
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmingSignOut = false
                    scope.launch { onSignOut() }
                }) {
                    Text(
                        localization.localizedText("sync.hosted.account.signOut"),
                        color = c.danger,
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmingSignOut = false }) {
                    Text(localization.localizedText("common.actions.cancel"))
                }
            },
            modifier = Modifier,
        )
    }
}
