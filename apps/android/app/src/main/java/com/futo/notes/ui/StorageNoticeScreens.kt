package com.futo.notes.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import java.io.File

/**
 * Shown when DEVICE mode was chosen but "All files access" is not granted: a
 * system revoke, or a reinstall, which restores the saved mode from Android's
 * backup but never the grant. Names [folder], the notes it would open, and
 * routes to the grant flow, with an escape to private app storage so the user
 * is never stuck on an unreadable vault.
 */
@Composable
fun StorageRegrantScreen(folder: File, onGrant: () -> Unit, onUseAppStorage: () -> Unit) {
    val localization = LocalLocalization.current
    Surface(color = FutoTheme.colors.surface, modifier = Modifier.fillMaxSize()) {
        NoticeScreen(
            heading = localization.localizedText("storage.android.permission.heading"),
            body = localization.localizedText(
                "storage.android.permission.regrantExplanation",
                mapOf("path" to folder.path),
            ),
            footnote = localization.localizedText("storage.android.permission.privacy"),
            primaryLabel = localization.localizedText("storage.android.permission.grantAccess"),
            onPrimary = onGrant,
            secondaryLabel = localization.localizedText("storage.android.permission.usePrivateStorage"),
            onSecondary = onUseAppStorage,
        )
    }
}

/**
 * The notes folder is gone (deleted, its SD card out): a chosen Device folder
 * at launch, or any folder while the app runs. It is never recreated, so this
 * names it and waits for Try again or
 * choose another folder ([onChooseFolder], null = the default one). Where
 * Device storage does not exist ([deviceModeSupported] false: before Android 11)
 * there is no folder to pick, so private app storage ([onUseAppStorage]) is
 * the only other place offered.
 */
@Composable
fun MissingFolderScreen(
    folder: File,
    deviceModeSupported: Boolean,
    onTryAgain: () -> Unit,
    onRequestDeviceAccess: (onGranted: () -> Unit) -> Unit,
    onChooseFolder: (File?) -> Unit,
    onUseAppStorage: () -> Unit,
    openFailed: Boolean = false,
) {
    val localization = LocalLocalization.current
    DeviceFolderChooser(
        currentFolder = folder,
        onRequestDeviceAccess = onRequestDeviceAccess,
        onChooseFolder = onChooseFolder,
        modal = true,
    ) { chooseFolder ->
        PuppetVerbScope(modal = true) {
            listOf(
                PuppetVerb("TryFolderAgain") { onTryAgain() },
                if (deviceModeSupported) {
                    PuppetVerb("ChooseStorageFolder") { chooseFolder() }
                } else {
                    PuppetVerb("UseAppStorage") { onUseAppStorage() }
                },
            )
        }
        Surface(color = FutoTheme.colors.surface, modifier = Modifier.fillMaxSize()) {
            NoticeScreen(
                heading = localization.localizedText(
                    if (openFailed) "storage.missingFolder.android.openFailed" else "storage.missingFolder.heading",
                ),
                body = if (openFailed) folder.path else localization.localizedText(
                    "storage.missingFolder.android.body",
                    mapOf("folderPath" to folder.path),
                ),
                footnote = null,
                primaryLabel = localization.localizedText("storage.missingFolder.tryAgain"),
                onPrimary = onTryAgain,
                secondaryLabel = localization.localizedText(
                    if (deviceModeSupported) "storage.unavailableBanner.chooseFolder"
                    else "storage.android.permission.usePrivateStorage",
                ),
                onSecondary = if (deviceModeSupported) chooseFolder else onUseAppStorage,
            )
        }
    }
}

@Composable
internal fun NoticeScreen(
    heading: String,
    body: String,
    footnote: String?,
    primaryLabel: String,
    onPrimary: () -> Unit,
    secondaryLabel: String,
    onSecondary: () -> Unit,
) {
    val c = FutoTheme.colors
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(24.dp),
    ) {
        Spacer(Modifier.height(32.dp))
        Icon(Icons.Filled.Folder, contentDescription = null, tint = c.textAccent, modifier = Modifier.size(40.dp))
        Spacer(Modifier.height(16.dp))
        Text(heading, style = FutoType.h2, color = c.textPrimary)
        Spacer(Modifier.height(12.dp))
        Text(body, style = FutoType.body, color = c.textSecondary)
        footnote?.let {
            Spacer(Modifier.height(12.dp))
            Text(it, style = FutoType.caption, color = c.textMuted)
        }
        Spacer(Modifier.height(32.dp))
        Button(
            onClick = onPrimary,
            colors = ButtonDefaults.buttonColors(containerColor = c.accent, contentColor = c.textOnInk),
            shape = RoundedCornerShape(FutoRadius.pill),
            modifier = Modifier.fillMaxWidth().height(52.dp),
        ) {
            Text(primaryLabel, style = FutoType.body, fontWeight = FontWeight.SemiBold)
        }
        Spacer(Modifier.height(8.dp))
        OutlinedButton(
            onClick = onSecondary,
            shape = RoundedCornerShape(FutoRadius.pill),
            border = BorderStroke(1.dp, c.border),
            modifier = Modifier.fillMaxWidth().height(48.dp),
        ) {
            Text(secondaryLabel, style = FutoType.body, color = c.textSecondary)
        }
        Spacer(Modifier.height(24.dp))
    }
}
