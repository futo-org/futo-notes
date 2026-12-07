package com.futo.notes.ui.hosted

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * The recovery key, shown until the person says they saved it.
 *
 * Rust keeps the key in the secret store from `createVault` (or `newRecoveryKey`)
 * until Continue confirms it, so this screen comes back after a restart and
 * there is no way past it but Continue: no close, no skip, and system Back
 * does nothing here. Once confirmed, Rust forgets the key and nothing can show
 * it again. Copy and the system share sheet are the two ways off the device;
 * the checkbox gates Continue, and there is no type-back.
 */
@Composable
fun ColumnScope.RecoveryKeyStep(
    recoveryKey: String,
    /**
     * True when this replaces a key a person already had. The only difference
     * on screen: one line saying the old key stopped working (parent spec user
     * story 32).
     */
    replaced: Boolean,
    saved: Boolean,
    busy: Boolean,
    onSavedChange: (Boolean) -> Unit,
    onCopy: () -> Unit,
    onShare: () -> Unit,
    onContinue: suspend () -> Unit,
    /** Runs the taps: the section's scope, because a step's own work ends the step. */
    scope: CoroutineScope,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current

    BackHandler {}

    PuppetVerbScope {
        listOf(
            PuppetVerb("CopyRecoveryKey", controls = listOf("sync.hosted.recoveryKey.copy")) {
                refuseWhileBusy(busy)
                onCopy()
            },
            PuppetVerb("ShareRecoveryKey", controls = listOf("sync.hosted.recoveryKey.share")) {
                refuseWhileBusy(busy)
                onShare()
            },
            PuppetVerb(
                "SetRecoveryKeySaved",
                required = listOf("saved"),
                booleans = listOf("saved"),
            ) { arguments ->
                onSavedChange(arguments.getBoolean("saved"))
                mapOf("saved" to arguments.getBoolean("saved"))
            },
            PuppetVerb("ContinueRecoveryKey", controls = listOf("sync.hosted.recoveryKey.continue")) {
                if (!saved) throw PuppetVerbRefusal(409, "tick SetRecoveryKeySaved first")
                refuseWhileBusy(busy)
                onContinue()
            },
        )
    }

    HostedStepHeader(
        title = "sync.hosted.recoveryKey.title",
        explanation = "sync.hosted.recoveryKey.body",
    )

    if (replaced) {
        Text(
            localization.localizedText("sync.hosted.recoveryKey.replaced"),
            style = FutoType.body,
            color = c.textPrimary,
        )
    }

    Surface(
        color = c.surfaceSunken,
        shape = RoundedCornerShape(FutoRadius.md),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            // Four groups a line, so a line never breaks inside a group.
            recoveryKey.split("-").chunked(4).joinToString("\n") { it.joinToString("-") },
            style = FutoType.body.copy(fontFamily = FontFamily.Monospace),
            color = c.textPrimary,
            modifier = Modifier
                .padding(horizontal = 16.dp, vertical = 14.dp)
                .semantics {
                    contentDescription = localization.localizedText(
                        "sync.hosted.recoveryKey.accessibilityLabel",
                    ) + ": " + recoveryKey
                },
        )
    }

    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        OutlinedButton(
            enabled = !busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = onCopy,
        ) {
            Icon(Icons.Filled.ContentCopy, contentDescription = null, tint = c.textSecondary)
            Text(
                localization.localizedText("sync.hosted.recoveryKey.copy"),
                color = c.textSecondary,
                modifier = Modifier.padding(start = 8.dp),
            )
        }
        OutlinedButton(
            enabled = !busy,
            shape = RoundedCornerShape(FutoRadius.md),
            onClick = onShare,
        ) {
            Icon(Icons.Filled.Share, contentDescription = null, tint = c.textSecondary)
            Text(
                localization.localizedText("sync.hosted.recoveryKey.share"),
                color = c.textSecondary,
                modifier = Modifier.padding(start = 8.dp),
            )
        }
    }

    Text(
        localization.localizedText("sync.hosted.recoveryKey.warning"),
        style = FutoType.small,
        color = c.danger,
    )
    Text(
        localization.localizedText("sync.hosted.recoveryKey.shownOnce"),
        style = FutoType.small,
        color = c.textSecondary,
    )

    Row(verticalAlignment = Alignment.CenterVertically) {
        Checkbox(checked = saved, onCheckedChange = onSavedChange)
        Text(
            localization.localizedText("sync.hosted.recoveryKey.confirmSaved"),
            style = FutoType.body,
            color = c.textPrimary,
        )
    }

    Button(
        enabled = saved && !busy,
        colors = ButtonDefaults.buttonColors(
            containerColor = c.accent,
            contentColor = Color.White,
        ),
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = { scope.launch { onContinue() } },
    ) {
        Text(localization.localizedText("sync.hosted.recoveryKey.continue"))
    }
}
