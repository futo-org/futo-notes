package com.futo.notes.ui.pairing

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.sync.pairing.SyncPairing
import com.futo.notes.ui.Divider
import com.futo.notes.ui.SettingsGroup
import com.futo.notes.ui.SettingsRow
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.launch
import uniffi.futo_notes_ffi.AccessSession
import uniffi.futo_notes_ffi.SessionKind

private fun relative(localization: Localization, timestamp: String): String =
    SyncPairing.epochMillis(timestamp)?.let(localization::localizedRelativeTime) ?: timestamp

/**
 * Sync → Devices & access: everything that can reach the notes. Own devices
 * and agents (tap a `removable` row for detail and Remove: agents always,
 * devices on hosted only), and invites nobody has used yet (Cancel).
 */
@Composable
fun DevicesAccessScreen(pairing: SyncPairing, onOpenAgent: (String) -> Unit, onBack: () -> Unit) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { pairing.loadAccess() }
    val list = pairing.accessList

    PuppetVerbScope {
        buildList {
            // Every removable row: the verb opens its detail, where Remove is.
            val agents = list?.sessions?.filter { it.removable }.orEmpty()
            add(
                PuppetVerb("OpenAgent", optional = listOf("sessionId", "name")) { arguments ->
                    val id = arguments.optString("sessionId").ifEmpty { null }
                    val name = arguments.optString("name").ifEmpty { null }
                    val agent = agents.firstOrNull { (id != null && it.id == id) || (name != null && it.deviceName == name) }
                        ?: throw PuppetVerbRefusal(
                            404,
                            "no such removable device or agent; rows: " + agents.joinToString { "${it.deviceName} (${it.id})" },
                        )
                    onOpenAgent(agent.id)
                },
            )
            val invites = list?.invites.orEmpty()
            if (list?.pairing == true && invites.isNotEmpty()) {
                add(
                    PuppetVerb("CancelPendingInvite", required = listOf("inviteId"), controls = listOf("common.actions.cancel")) { arguments ->
                        val id = arguments.getString("inviteId")
                        if (invites.none { it.id == id }) {
                            throw PuppetVerbRefusal(404, "no unused invite $id")
                        }
                        pairing.cancelPendingInvite(id)
                        mapOf("invites" to pairing.accessList?.invites?.size)
                    },
                )
            }
            if (pairing.accessLoadFailed) {
                add(PuppetVerb("RetryAccess", controls = listOf("sync.access.retry")) { pairing.loadAccess() })
            }
        }
    }

    PairingScaffold(localization.localizedText("sync.access.title"), onBack) {
        if (pairing.accessLoadFailed) {
            Text(localization.localizedText("sync.access.loadFailed"), style = FutoType.small, color = c.danger)
            Button(
                colors = emberButtonColors(),
                shape = RoundedCornerShape(FutoRadius.md),
                onClick = { scope.launch { pairing.loadAccess() } },
            ) { Text(localization.localizedText("sync.access.retry")) }
        }
        if (list == null) return@PairingScaffold

        val devices = SyncPairing.devices(list)
        SettingsGroup(localization.localizedText("sync.access.devicesHeading")) {
            devices.forEachIndexed { index, device ->
                if (index > 0) Divider()
                SettingsRow(
                    title = sessionName(localization, device),
                    subtitle = if (device.current) {
                        localization.localizedText("sync.access.thisDevice")
                    } else {
                        localization.localizedText(
                            "sync.access.lastUsed",
                            mapOf("time" to relative(localization, device.lastUsedAt)),
                        )
                    },
                    onClick = if (device.removable) ({ onOpenAgent(device.id) }) else null,
                ) { if (device.removable) Chevron() }
            }
        }

        val agents = SyncPairing.agents(list)
        SettingsGroup(localization.localizedText("sync.access.agentsHeading")) {
            if (agents.isEmpty()) {
                SettingsRow(title = localization.localizedText("sync.access.noAgents"), titleColor = c.textMuted)
            }
            agents.forEachIndexed { index, agent ->
                if (index > 0) Divider()
                SettingsRow(
                    title = sessionName(localization, agent),
                    subtitle = localization.localizedText(
                        SyncPairing.agentSubtitleKey(agent.access),
                        mapOf("time" to relative(localization, agent.lastUsedAt)),
                    ),
                    onClick = { onOpenAgent(agent.id) },
                ) { Chevron() }
            }
        }

        if (list.pairing && list.invites.isNotEmpty()) {
            SettingsGroup(localization.localizedText("sync.access.invitesHeading")) {
                list.invites.forEachIndexed { index, invite ->
                    if (index > 0) Divider()
                    SettingsRow(
                        title = localization.localizedText(SyncPairing.inviteTitleKey(invite.access)),
                        subtitle = localization.localizedText(
                            "sync.access.inviteExpires",
                            mapOf(
                                "minutes" to SyncPairing.inviteMinutesLeft(
                                    invite.expiresAt,
                                    System.currentTimeMillis(),
                                ),
                            ),
                        ),
                    ) {
                        TextButton(onClick = { scope.launch { pairing.cancelPendingInvite(invite.id) } }) {
                            Text(
                                localization.localizedText("common.actions.cancel"),
                                color = c.danger,
                                style = FutoType.small,
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Devices & access → one agent: what it can do, when and from where it
 * connected, when it last synced, and Remove access.
 */
@Composable
fun AgentAccessScreen(pairing: SyncPairing, sessionId: String, onSignedOut: () -> Unit, onBack: () -> Unit) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val session: AccessSession? = pairing.session(sessionId)
    var confirmingRemove by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { pairing.clearRemoveFailed() }

    PuppetVerbScope {
        if (session == null || !session.removable) {
            emptyList()
        } else {
            listOf(PuppetVerb("RemoveAccess", controls = listOf("sync.access.remove")) { confirmingRemove = true })
        }
    }

    PairingScaffold(session?.let { sessionName(localization, it) } ?: "", onBack) {
        if (session == null) return@PairingScaffold
        val isAgent = session.kind == SessionKind.AGENT
        SettingsGroup(
            localization.localizedText(if (isAgent) "sync.access.agentsHeading" else "sync.access.devicesHeading"),
        ) {
            if (isAgent) {
                DetailRow(
                    localization.localizedText("sync.pairing.accessLabel"),
                    localization.localizedText(SyncPairing.accessValueKey(session.access)),
                )
                Divider()
            }
            DetailRow(
                localization.localizedText("sync.access.connectedLabel"),
                SyncPairing.epochMillis(session.createdAt)?.let(localization::localizedDateTime) ?: session.createdAt,
            )
            session.ip?.let {
                Divider()
                // What the server saw, verbatim.
                DetailRow(localization.localizedText("sync.access.fromLabel"), it)
            }
            Divider()
            DetailRow(
                localization.localizedText("sync.access.lastUsedLabel"),
                relative(localization, session.lastUsedAt),
            )
        }
        if (session.removable) {
            TextButton(modifier = Modifier.fillMaxWidth(), onClick = { confirmingRemove = true }) {
                Text(localization.localizedText("sync.access.remove"), color = c.danger, style = FutoType.body)
            }
        }
        if (pairing.removeFailed) {
            Text(localization.localizedText("sync.access.removeFailed"), style = FutoType.small, color = c.danger)
        }
    }
    if (confirmingRemove && session != null && session.removable) {
        RemoveAccessDialog(
            pairing = pairing,
            session = session,
            onRemoved = onBack,
            onSignedOut = onSignedOut,
            onDismiss = { confirmingRemove = false },
        )
    }
}

@Composable
private fun DetailRow(label: String, value: String) {
    val c = FutoTheme.colors
    SettingsRow(title = label) {
        Text(value, style = FutoType.small, color = c.textSecondary)
    }
}
