package com.futo.notes.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.storage.NotesStorage
import com.futo.notes.ui.theme.FutoTheme
import java.io.File

private enum class FolderChooserStage { CLOSED, PERMISSION, PICKER }

@Composable
internal fun DeviceFolderChooser(
    currentFolder: File?,
    onRequestDeviceAccess: (onGranted: () -> Unit) -> Unit,
    onChooseFolder: (File?) -> Unit,
    modal: Boolean = false,
    content: @Composable (onOpen: () -> Unit) -> Unit,
) {
    var stage by remember { mutableStateOf(FolderChooserStage.CLOSED) }

    fun closeChooser(): Unit {
        stage = FolderChooserStage.CLOSED
    }

    fun openChooser(): Unit {
        stage = if (NotesStorage.hasDeviceAccess()) FolderChooserStage.PICKER else FolderChooserStage.PERMISSION
    }

    when (stage) {
        FolderChooserStage.CLOSED -> content(::openChooser)
        FolderChooserStage.PERMISSION -> DeviceFolderPermission(
            onGrant = { onRequestDeviceAccess { stage = FolderChooserStage.PICKER } },
            onBack = ::closeChooser,
            modal = modal,
        )
        FolderChooserStage.PICKER -> FolderPicker(
            currentFolder = currentFolder,
            onUse = { folder ->
                closeChooser()
                onChooseFolder(folder)
            },
            onClose = ::closeChooser,
        )
    }
}

@Composable
private fun DeviceFolderPermission(onGrant: () -> Unit, onBack: () -> Unit, modal: Boolean) {
    val localization = LocalLocalization.current
    BackHandler(onBack = onBack)
    PuppetVerbScope(modal = modal) {
        listOf(
            PuppetVerb("ContinueStorage", controls = listOf("common.actions.continue")) { onGrant() },
            PuppetVerb("DismissStorageRationale", controls = listOf("common.actions.back")) { onBack() },
        )
    }
    Surface(color = FutoTheme.colors.surface, modifier = Modifier.fillMaxSize()) {
        NoticeScreen(
            heading = localization.localizedText("storage.android.permission.heading"),
            body = localization.localizedText("storage.android.permission.explanation"),
            footnote = localization.localizedText("storage.android.permission.privacy"),
            primaryLabel = localization.localizedText("common.actions.continue"),
            onPrimary = onGrant,
            secondaryLabel = localization.localizedText("common.actions.back"),
            onSecondary = onBack,
        )
    }
}
