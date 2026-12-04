package com.futo.notes.ui.pairing

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.sync.pairing.SyncPairing
import com.futo.notes.ui.components.ConfirmDialog
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import uniffi.futo_notes_ffi.AccessSession

/** The name an agent gave itself, verbatim; a device that gave none is "Unnamed device". */
internal fun sessionName(localization: Localization, session: AccessSession): String =
    session.deviceName?.takeIf { it.isNotBlank() }
        ?: session.userAgent.takeIf { it.isNotBlank() }
        ?: localization.localizedText("sync.access.unnamedDevice")

@Composable
internal fun ColumnScope.InviteUsed(pairing: SyncPairing, onDone: () -> Unit) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val session = pairing.connected
    var confirmingRemove by remember { mutableStateOf(false) }

    PuppetVerbScope {
        buildList {
            add(PuppetVerb("FinishPairing", controls = listOf("common.actions.done")) { onDone() })
            if (session != null) {
                add(
                    PuppetVerb("RemovePairedAgent", controls = listOf("sync.access.remove")) {
                        confirmingRemove = true
                    },
                )
            }
        }
    }

    Spacer(Modifier.height(24.dp))
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .align(Alignment.CenterHorizontally)
            .size(56.dp)
            .background(c.surfaceSelected, CircleShape),
    ) {
        Icon(Icons.Filled.Check, contentDescription = null, tint = c.success, modifier = Modifier.size(28.dp))
    }
    Text(
        localization.localizedText(
            "sync.pairing.connectedTitle",
            // The session is gone already when the agent logged out (or was
            // removed) before this screen's poll saw the invite used.
            mapOf(
                "deviceName" to (
                    session?.let { sessionName(localization, it) }
                        ?: localization.localizedText("sync.access.unnamedDevice")
                    ),
            ),
        ),
        style = FutoType.h3,
        color = c.textPrimary,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth(),
    )
    if (session != null) {
        Surface(
            color = c.surface,
            shape = RoundedCornerShape(FutoRadius.md),
            border = BorderStroke(1.dp, c.border),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Column {
                    Text(localization.localizedText("sync.pairing.accessLabel"), style = FutoType.caption, color = c.textMuted)
                    Text(
                        localization.localizedText(SyncPairing.accessValueKey(session.access)),
                        style = FutoType.body,
                        color = c.textPrimary,
                    )
                }
                HorizontalDivider(color = c.border)
                Column {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            localization.localizedText("sync.pairing.connectedLabel"),
                            style = FutoType.caption,
                            color = c.textMuted,
                            modifier = Modifier.weight(1f),
                        )
                        Surface(color = c.surfaceSunken, shape = RoundedCornerShape(FutoRadius.pill)) {
                            Text(
                                localization.localizedText("sync.pairing.serverSaw"),
                                style = FutoType.micro,
                                color = c.success,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                            )
                        }
                    }
                    Text(connectedValue(localization, session), style = FutoType.body, color = c.textPrimary)
                }
            }
        }
    }
    Text(
        localization.localizedText("sync.pairing.notExpected"),
        style = FutoType.small,
        color = c.textMuted,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth(),
    )
    Button(
        colors = emberButtonColors(),
        shape = RoundedCornerShape(FutoRadius.md),
        modifier = Modifier.fillMaxWidth(),
        onClick = onDone,
    ) { Text(localization.localizedText("common.actions.done")) }
    if (session != null) {
        TextButton(
            modifier = Modifier.align(Alignment.CenterHorizontally),
            onClick = { confirmingRemove = true },
        ) {
            Text(localization.localizedText("sync.access.remove"), color = c.danger, style = FutoType.small)
        }
    }
    if (confirmingRemove && session != null) {
        RemoveAccessDialog(
            pairing = pairing,
            session = session,
            onRemoved = onDone,
            onDismiss = { confirmingRemove = false },
        )
    }
    if (pairing.removeFailed) {
        Text(localization.localizedText("sync.access.removeFailed"), style = FutoType.small, color = c.danger)
    }
    // A fresh failure belongs to this screen only.
    LaunchedEffect(Unit) { pairing.clearRemoveFailed() }
}

/** "When · the address the server saw", or just when if it saw none. */
internal fun connectedValue(localization: Localization, session: AccessSession): String {
    val time = SyncPairing.epochMillis(session.createdAt)?.let(localization::localizedDateTime) ?: session.createdAt
    val ip = session.ip ?: return time
    return localization.localizedText("sync.pairing.connectedValue", mapOf("time" to time, "ipAddress" to ip))
}

/** Remove access, behind the confirmation that says what removal cannot undo. */
@Composable
internal fun RemoveAccessDialog(
    pairing: SyncPairing,
    session: AccessSession,
    onRemoved: () -> Unit,
    onSignedOut: () -> Unit = onRemoved,
    onDismiss: () -> Unit,
) {
    val localization = LocalLocalization.current
    ConfirmDialog(
        title = localization.localizedText(
            "sync.access.removeTitle",
            mapOf("deviceName" to sessionName(localization, session)),
        ),
        body = localization.localizedText("sync.access.removeBody"),
        confirmLabelKey = "sync.access.removeConfirm",
        onConfirm = {
            onDismiss()
            when (pairing.removeAccess(session.id)) {
                SyncPairing.Removal.REMOVED -> onRemoved()
                SyncPairing.Removal.SIGNED_OUT -> onSignedOut()
                SyncPairing.Removal.FAILED -> Unit
            }
        },
        onDismiss = onDismiss,
    )
}

@Composable
internal fun ColumnScope.InviteExpired(pairing: SyncPairing) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    PuppetVerbScope {
        listOf(PuppetVerb("NewInvite", controls = listOf("sync.pairing.newInvite")) { pairing.startPairing() })
    }
    Spacer(Modifier.height(24.dp))
    Text(
        localization.localizedText("sync.pairing.expiredTitle"),
        style = FutoType.h3,
        color = c.textPrimary,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth(),
    )
    Text(
        localization.localizedText("sync.pairing.expiredBody"),
        style = FutoType.small,
        color = c.textSecondary,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth(),
    )
    Button(
        colors = emberButtonColors(),
        shape = RoundedCornerShape(FutoRadius.md),
        modifier = Modifier.fillMaxWidth(),
        onClick = { pairing.startPairing() },
    ) { Text(localization.localizedText("sync.pairing.newInvite")) }
}
