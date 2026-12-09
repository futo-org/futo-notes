package com.futo.notes.ui.hosted

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Creates the hosted vault. Nothing to type: Rust makes the vault key and a
 * recovery key, and the next screen is the one that shows that key.
 */
@Composable
fun ColumnScope.CreateVaultStep(
    busy: Boolean,
    onCreate: suspend () -> Unit,
    /** Runs the taps: the section's scope, because a step's own work ends the step. */
    scope: CoroutineScope,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current

    PuppetVerbScope {
        listOf(
            PuppetVerb(
                "CreateVault",
                controls = listOf("sync.hosted.createVault.button", "sync.working"),
            ) {
                refuseWhileBusy(busy)
                onCreate()
            },
        )
    }

    HostedStepHeader(
        title = "sync.hosted.createVault.title",
        explanation = "sync.hosted.createVault.body",
    )

    Button(
        enabled = !busy,
        colors = ButtonDefaults.buttonColors(
            containerColor = c.accent,
            contentColor = Color.White,
        ),
        shape = RoundedCornerShape(FutoRadius.md),
        onClick = { scope.launch { onCreate() } },
    ) {
        Text(
            if (busy) {
                localization.localizedText("sync.working")
            } else {
                localization.localizedText("sync.hosted.createVault.button")
            },
        )
    }
}
