package com.futo.notes.ui.pairing

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.puppet.recordPuppetCopy
import com.futo.notes.sync.hosted.formatPairingCountdown
import com.futo.notes.sync.pairing.SyncPairing
import com.futo.notes.sync.pairing.SyncPairing.Step
import com.futo.notes.ui.components.MicroLabel
import com.futo.notes.ui.components.TopBar
import com.futo.notes.ui.theme.FutoMono
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.futo_notes_ffi.Invite
import uniffi.futo_notes_ffi.PairingAccess
import uniffi.futo_notes_ffi.pairingCliInfoUrl
import uniffi.futo_notes_ffi.pairingInviteMinutes

/** How often the invite screen asks whether the invite was used (contract: 2 s). */
private const val POLL_MILLIS = 2_000L

/** How long "Copied" stands in for "Copy prompt". */
private const val COPIED_MILLIS = 2_000L

/**
 * Sync → Pair a device or agent. One pushed screen through the whole invite:
 * choose the access, then the prompt with its countdown, then who connected
 * (or that it expired). Back leaves the invite alive; only Cancel invite ends it.
 */
@Composable
fun PairScreen(pairing: SyncPairing, onBack: () -> Unit) {
    val localization = LocalLocalization.current
    val title = when (pairing.step) {
        Step.CHOOSE -> localization.localizedText("sync.pairing.title")
        Step.READY -> localization.localizedText("sync.pairing.readyTitle")
        Step.CONNECTED -> localization.localizedText("sync.pairing.usedTitle")
        Step.EXPIRED -> localization.localizedText("sync.pairing.expiredScreenTitle")
    }
    PairingScaffold(title, onBack) {
        when (pairing.step) {
            Step.CHOOSE -> ChooseAccess(pairing)
            Step.READY -> pairing.invite?.let { InviteReady(pairing, it) }
            Step.CONNECTED -> InviteUsed(pairing, onBack)
            Step.EXPIRED -> InviteExpired(pairing)
        }
    }
}

/** The settings-screen frame the pairing screens share: a back arrow and a scrolling column. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PairingScaffold(title: String, onBack: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    Scaffold(
        containerColor = c.surface,
        topBar = {
            TopBar(
                title = { Text(title, style = FutoType.title, color = c.textPrimary) },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowBack,
                            contentDescription = localization.localizedText("common.actions.back"),
                            tint = c.textSecondary,
                        )
                    }
                },
            )
        },
    ) { padding ->
        Column(
            Modifier
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(16.dp)
                .fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            content = content,
        )
    }
}

@Composable
internal fun emberButtonColors() = ButtonDefaults.buttonColors(
    containerColor = FutoTheme.colors.accent,
    contentColor = Color.White,
)

private fun parseAccess(value: String): PairingAccess = when (value) {
    "read" -> PairingAccess.READ
    "write" -> PairingAccess.WRITE
    else -> throw PuppetVerbRefusal(400, "access is read or write")
}

@Composable
private fun ColumnScope.ChooseAccess(pairing: SyncPairing) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val scope = rememberCoroutineScope()
    val minutes = pairingInviteMinutes().toInt()

    PuppetVerbScope {
        listOf(
            PuppetVerb(
                "ChooseInviteAccess",
                required = listOf("access"),
                controls = listOf("sync.pairing.accessRead", "sync.pairing.accessWrite"),
            ) { arguments ->
                pairing.access = parseAccess(arguments.getString("access"))
                mapOf("access" to arguments.getString("access"))
            },
            PuppetVerb(
                "CreateInvite",
                optional = listOf("access"),
                controls = listOf("sync.pairing.createInvite", "sync.pairing.creating"),
            ) { arguments ->
                arguments.optString("access").ifEmpty { null }?.let { pairing.access = parseAccess(it) }
                pairing.createInvite()
                pairing.pairError?.let { throw PuppetVerbRefusal(409, localization.localizedText(it)) }
                mapOf("step" to pairing.step.name.lowercase(), "expiresAt" to pairing.invite?.expiresAt)
            },
        )
    }

    Text(localization.localizedText("sync.pairing.intro"), style = FutoType.small, color = c.textSecondary)
    MicroLabel(
        localization.localizedText("sync.pairing.accessHeading"),
        Modifier.padding(start = 4.dp, top = 8.dp),
    )
    Surface(
        color = c.surface,
        shape = RoundedCornerShape(FutoRadius.md),
        border = BorderStroke(1.dp, c.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column {
            AccessOption(
                selected = pairing.access == PairingAccess.READ,
                title = localization.localizedText("sync.pairing.accessRead"),
                detail = localization.localizedText("sync.pairing.accessReadDetail"),
                onSelect = { pairing.access = PairingAccess.READ },
            )
            com.futo.notes.ui.Divider()
            AccessOption(
                selected = pairing.access == PairingAccess.WRITE,
                title = localization.localizedText("sync.pairing.accessWrite"),
                detail = localization.localizedText("sync.pairing.accessWriteDetail"),
                onSelect = { pairing.access = PairingAccess.WRITE },
            )
        }
    }
    Button(
        enabled = !pairing.creating,
        colors = emberButtonColors(),
        shape = RoundedCornerShape(FutoRadius.md),
        modifier = Modifier.fillMaxWidth(),
        onClick = { scope.launch { pairing.createInvite() } },
    ) {
        Text(
            localization.localizedText(
                if (pairing.creating) "sync.pairing.creating" else "sync.pairing.createInvite",
            ),
        )
    }
    Text(
        localization.localizedText("sync.pairing.finePrint", mapOf("minutes" to minutes)),
        style = FutoType.caption,
        color = c.textMuted,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth(),
    )
    pairing.pairError?.let {
        Text(localization.localizedText(it), style = FutoType.small, color = c.danger)
    }
}

@Composable
private fun AccessOption(selected: Boolean, title: String, detail: String, onSelect: () -> Unit) {
    val c = FutoTheme.colors
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .selectable(selected = selected, role = Role.RadioButton, onClick = onSelect)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        RadioButton(
            selected = selected,
            onClick = null,
            colors = RadioButtonDefaults.colors(selectedColor = c.accent),
        )
        Spacer(Modifier.width(12.dp))
        Column {
            Text(title, style = FutoType.body, color = c.textPrimary)
            Text(detail, style = FutoType.caption, color = c.textMuted)
        }
    }
}

/** The prompt an agent is given: the catalog's words around the link. */
internal fun invitePrompt(localization: Localization, invite: Invite): String =
    localization.localizedText(
        SyncPairing.promptKey(invite.access),
        mapOf(
            "cliUrl" to pairingCliInfoUrl(),
            "link" to invite.link,
            "minutes" to pairingInviteMinutes().toInt(),
        ),
    )

private fun copyText(context: Context, label: String, text: String) {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    clipboard.setPrimaryClip(ClipData.newPlainText(label, text))
    recordPuppetCopy(text)
}

@Composable
private fun ColumnScope.InviteReady(pairing: SyncPairing, invite: Invite) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val prompt = invitePrompt(localization, invite)
    var copiedAt by remember(invite.id) { mutableLongStateOf(0L) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }

    // A display of the server's deadline, nothing more: the server says when
    // the invite is dead, and the poll moves the screen.
    LaunchedEffect(invite.id) {
        while (true) {
            now = System.currentTimeMillis()
            delay(1_000L - now % 1_000L)
        }
    }
    LaunchedEffect(invite.id) {
        while (true) {
            delay(POLL_MILLIS)
            pairing.pollInvite()
        }
    }
    val copied = copiedAt != 0L && now - copiedAt < COPIED_MILLIS
    fun copy() {
        copyText(context, localization.localizedText("sync.pairing.readyTitle"), prompt)
        copiedAt = System.currentTimeMillis()
        now = copiedAt
        scope.launch {
            delay(COPIED_MILLIS)
            now = System.currentTimeMillis()
        }
    }

    PuppetVerbScope {
        listOf(
            PuppetVerb("CopyInvitePrompt", controls = listOf("sync.pairing.copyPrompt", "sync.pairing.copied")) {
                copy()
                mapOf("prompt" to prompt, "link" to invite.link)
            },
            PuppetVerb("CancelInvite", controls = listOf("sync.pairing.cancelInvite")) {
                pairing.cancelInvite()
                mapOf("step" to pairing.step.name.lowercase())
            },
        )
    }

    Text(localization.localizedText("sync.pairing.pasteHint"), style = FutoType.small, color = c.textSecondary)
    Surface(
        color = c.surfaceSunken,
        shape = RoundedCornerShape(FutoRadius.md),
        border = BorderStroke(1.dp, c.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        SelectionContainer {
            Text(
                prompt,
                style = FutoType.caption.copy(fontFamily = FutoMono),
                color = c.textPrimary,
                modifier = Modifier.padding(12.dp),
            )
        }
    }
    Button(
        colors = emberButtonColors(),
        shape = RoundedCornerShape(FutoRadius.md),
        modifier = Modifier.fillMaxWidth(),
        onClick = { copy() },
    ) {
        Text(localization.localizedText(if (copied) "sync.pairing.copied" else "sync.pairing.copyPrompt"))
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
        modifier = Modifier.fillMaxWidth(),
    ) {
        CircularProgressIndicator(Modifier.size(14.dp), color = c.textMuted, strokeWidth = 2.dp)
        Spacer(Modifier.width(8.dp))
        Text(
            localization.localizedText(
                "sync.pairing.waiting",
                mapOf("remaining" to formatPairingCountdown(SyncPairing.secondsLeft(invite, now))),
            ),
            style = FutoType.small,
            color = c.textSecondary,
        )
    }
    TextButton(
        modifier = Modifier.align(Alignment.CenterHorizontally),
        onClick = { scope.launch { pairing.cancelInvite() } },
    ) {
        Text(localization.localizedText("sync.pairing.cancelInvite"), color = c.danger, style = FutoType.small)
    }
    // A cancel that failed keeps the invite on screen; say why here.
    pairing.pairError?.let {
        Text(localization.localizedText(it), style = FutoType.small, color = c.danger)
    }
}
