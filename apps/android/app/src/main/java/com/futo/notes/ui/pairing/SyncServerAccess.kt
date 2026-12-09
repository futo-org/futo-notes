package com.futo.notes.ui.pairing

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.puppet.recordPuppetOpen
import com.futo.notes.sync.pairing.SyncPairing
import com.futo.notes.ui.Divider
import com.futo.notes.ui.SettingsGroup
import com.futo.notes.ui.SettingsRow
import com.futo.notes.ui.openExternalUrl
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import uniffi.futo_notes_ffi.pairingServerUpdateUrl

/** Opens the server README's Updating section in the browser. */
internal fun openServerUpdateGuide(context: Context) {
    val url = pairingServerUpdateUrl()
    recordPuppetOpen(url)
    openExternalUrl(context, url)
}

/**
 * The Sync screen's verbs for the two groups below, while a self-hosted session
 * is connected. Pairing is refused, as its row is disabled, on a server too old
 * to pair.
 */
private fun serverAccessVerbs(
    pairing: SyncPairing,
    context: Context,
    onOpenPair: () -> Unit,
    onOpenAccess: () -> Unit,
): List<PuppetVerb> = listOf(
    PuppetVerb("OpenPairing", controls = listOf("sync.pairing.open")) {
        if (pairing.tooOldForPairing) {
            throw PuppetVerbRefusal(409, "this server needs updating before it can pair agents")
        }
        onOpenPair()
    },
    PuppetVerb("OpenDevicesAccess", controls = listOf("sync.access.title")) { onOpenAccess() },
    PuppetVerb("OpenServerUpdateGuide", controls = listOf("sync.serverInfo.updateLink")) {
        openServerUpdateGuide(context)
        mapOf("opened" to pairingServerUpdateUrl())
    },
)

/** "Your server": its address, the version it reports, and how to update it. */
@Composable
internal fun ServerInfoGroup(pairing: SyncPairing, serverUrl: String) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val context = LocalContext.current
    LaunchedEffect(serverUrl) { pairing.loadServerInfo() }

    SettingsGroup(localization.localizedText("sync.serverInfo.heading")) {
        SettingsRow(title = localization.localizedText("sync.serverUrl")) {
            // The address is the person's own data: verbatim.
            Text(serverUrl, style = FutoType.small, color = c.textSecondary)
        }
        Divider()
        SettingsRow(title = localization.localizedText("sync.serverInfo.version")) {
            val info = pairing.serverInfo
            val version = when {
                info == null -> ""
                info.version.isEmpty() -> localization.localizedText("sync.serverInfo.versionUnknown")
                else -> info.version
            }
            Text(version, style = FutoType.small, color = c.textSecondary)
        }
        Divider()
        SettingsRow(
            title = localization.localizedText("sync.serverInfo.updateLink"),
            titleColor = c.textAccent,
            onClick = { openServerUpdateGuide(context) },
        ) {
            Icon(
                Icons.AutoMirrored.Filled.OpenInNew,
                contentDescription = null,
                tint = c.textAccent,
                modifier = Modifier.size(18.dp),
            )
        }
    }
}

/**
 * "Access": pair a device or agent, and the Devices & access list with its
 * count. On a server too old to pair, the pair row is disabled and says why
 * beside the update link, rather than failing after a prompt was copied.
 */
@Composable
internal fun AccessGroup(pairing: SyncPairing, onOpenPair: () -> Unit, onOpenAccess: () -> Unit) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val context = LocalContext.current
    LaunchedEffect(Unit) { pairing.loadAccess() }
    val tooOld = pairing.tooOldForPairing
    // Both groups' controls; this one is drawn only while a self-hosted session is connected.
    PuppetVerbScope { serverAccessVerbs(pairing, context, onOpenPair, onOpenAccess) }

    SettingsGroup(localization.localizedText("sync.pairing.sectionHeading")) {
        SettingsRow(
            title = localization.localizedText("sync.pairing.open"),
            titleColor = if (tooOld) c.textMuted else c.textAccent,
            onClick = if (tooOld) null else onOpenPair,
        ) {
            if (!tooOld) Chevron()
        }
        Divider()
        SettingsRow(
            title = localization.localizedText("sync.access.title"),
            onClick = onOpenAccess,
        ) {
            pairing.accessList?.let {
                Text(
                    SyncPairing.accessCount(it).toString(),
                    style = FutoType.small,
                    color = c.textSecondary,
                )
            }
            Chevron()
        }
    }
    if (tooOld) {
        Surface(
            color = c.surfaceSelected,
            shape = RoundedCornerShape(FutoRadius.md),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
                Text(
                    localization.localizedText("sync.serverInfo.tooOldForPairing"),
                    style = FutoType.small,
                    color = c.textSecondary,
                )
                Text(
                    localization.localizedText("sync.serverInfo.updateLink"),
                    style = FutoType.small,
                    color = c.textAccent,
                    modifier = Modifier
                        .padding(top = 4.dp)
                        .clickable { openServerUpdateGuide(context) },
                )
            }
        }
    }
}

@Composable
internal fun Chevron() {
    Icon(
        Icons.AutoMirrored.Filled.KeyboardArrowRight,
        contentDescription = null,
        tint = FutoTheme.colors.textMuted,
        modifier = Modifier.size(20.dp),
    )
}
