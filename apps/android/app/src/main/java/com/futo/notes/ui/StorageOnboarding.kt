package com.futo.notes.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.SwapHoriz
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.StorageMode
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import java.io.File

/**
 * First-run / change-storage screen, mirroring Obsidian's vault-location screen.
 * When supported, DEVICE is the pre-selected RECOMMENDED option on first run;
 * from Settings the option in use is marked CURRENT. Device storage keeps notes
 * in a folder the user picks with [FolderPicker]: with none chosen yet, the
 * bottom button opens it; with one in use, the card shows it with a swap button
 * that opens it again, while Device storage is selected. A picked folder comes
 * back to this screen on the card; only the bottom button's Use “…” switches.
 * Without All-files access, a permission RATIONALE screen comes first, then the
 * system dialog ([onRequestDeviceAccess]). On API < 30, DEVICE is not supported
 * and APP is the only option.
 *
 * It never moves notes itself: [onChooseApp] and [onChooseFolder] hand the
 * choice back to the Activity. Used full-screen on
 * first run ([currentMode] null, no [onCancel] — there is no vault to go back
 * to) and as the Settings "Storage location" screen, where it is a nav-stack
 * entry so Back and Cancel are the same pop (github#28). [currentDeviceFolder]
 * is the Device folder in use, if any.
 */
@Composable
fun StorageOnboarding(
    currentMode: StorageMode?,
    currentDeviceFolder: File?,
    deviceModeSupported: Boolean,
    onRequestDeviceAccess: (onGranted: () -> Unit) -> Unit,
    onChooseApp: () -> Unit,
    onChooseFolder: (File?) -> Unit,
    onCancel: (() -> Unit)? = null,
) {
    var selected by remember(currentMode, deviceModeSupported) {
        mutableStateOf(NotesStorage.pickerInitialMode(currentMode ?: StorageMode.DEVICE, deviceModeSupported))
    }
    // Picked but not used yet: Back and Cancel drop it.
    var pickedFolder by remember { mutableStateOf<PickedDeviceFolder?>(null) }
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val shownFolder = pickedFolder?.displayFolder ?: currentDeviceFolder
    val choosesFolder = selected == StorageMode.DEVICE && shownFolder == null
    val usesPickedFolder = selected == StorageMode.DEVICE && pickedFolder != null
    val canContinue = usesPickedFolder || selected == StorageMode.APP && currentMode != StorageMode.APP

    fun continueWithSelection() {
        if (usesPickedFolder) onChooseFolder(pickedFolder?.chosenFolder) else onChooseApp()
    }

    DeviceFolderChooser(
        currentFolder = currentDeviceFolder,
        onRequestDeviceAccess = onRequestDeviceAccess,
        onChooseFolder = {
            pickedFolder = PickedDeviceFolder(it, NotesStorage.defaultDeviceRoot(NotesStorage.isDevBuild))
        },
    ) { chooseFolder ->
        PuppetVerbScope {
            listOf(
                PuppetVerb(
                    "SelectStorageMode",
                    required = listOf("mode"),
                    controls = listOf("storage.onboarding.deviceStorage", "storage.onboarding.appStorage"),
                ) { arguments ->
                    val mode = when (arguments.getString("mode").trim().lowercase()) {
                        "device" -> StorageMode.DEVICE.takeIf { deviceModeSupported }
                        "app" -> StorageMode.APP
                        else -> null
                    } ?: throw PuppetVerbRefusal(
                        400, if (deviceModeSupported) "mode is device or app" else "mode is app; this device has no device storage",
                    )
                    selected = mode
                    mapOf("mode" to mode.name.lowercase())
                },
                PuppetVerb(
                    "ContinueStorage",
                    controls = listOf("common.actions.continue"),
                ) {
                    if (!canContinue) throw PuppetVerbRefusal(409, "Continue is off: nothing new is selected")
                    val folder = pickedFolder?.displayFolder?.path?.takeIf { usesPickedFolder }
                    continueWithSelection()
                    mapOf("mode" to selected.name.lowercase(), "folder" to folder)
                },
                PuppetVerb(
                    "ChooseStorageFolder",
                    controls = listOf("storage.onboarding.chooseFolder", "storage.onboarding.changeFolder"),
                ) {
                    if (selected != StorageMode.DEVICE) throw PuppetVerbRefusal(409, "Device storage is not selected")
                    chooseFolder()
                },
            )
        }
        Surface(color = c.surface, modifier = Modifier.fillMaxSize()) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(24.dp),
            ) {
                Spacer(Modifier.height(24.dp))
                Text(
                    localization.localizedText("storage.onboarding.heading"),
                    style = FutoType.h2,
                    color = c.textPrimary,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    localization.localizedText("storage.onboarding.description"),
                    style = FutoType.body,
                    color = c.textMuted,
                )
                Spacer(Modifier.height(28.dp))

                if (deviceModeSupported) {
                    StorageOptionCard(
                        title = localization.localizedText("storage.onboarding.deviceStorage"),
                        icon = Icons.Filled.Folder,
                        // CURRENT marks the folder in use, which a picked one is not yet.
                        badge = badgeFor(StorageMode.DEVICE, currentMode, recommended = true)
                            .takeUnless { pickedFolder != null && currentMode == StorageMode.DEVICE },
                        selected = selected == StorageMode.DEVICE,
                        bullets = listOf(
                            localization.localizedText("storage.onboarding.deviceStorageAccess"),
                            localization.localizedText("storage.onboarding.deviceStoragePermission"),
                        ),
                        onClick = { selected = StorageMode.DEVICE },
                        folder = shownFolder,
                        onChangeFolder = chooseFolder,
                    )
                    Spacer(Modifier.height(12.dp))
                }
                StorageOptionCard(
                    title = localization.localizedText("storage.onboarding.appStorage"),
                    icon = Icons.Filled.Lock,
                    badge = badgeFor(StorageMode.APP, currentMode, recommended = !deviceModeSupported),
                    selected = selected == StorageMode.APP,
                    bullets = listOf(
                        localization.localizedText("storage.onboarding.appStoragePrivacy"),
                        localization.localizedText("storage.onboarding.appStorageUninstallWarning"),
                    ),
                    onClick = { selected = StorageMode.APP },
                )

                Spacer(Modifier.height(28.dp))
                Button(
                    onClick = { if (choosesFolder) chooseFolder() else continueWithSelection() },
                    enabled = choosesFolder || canContinue,
                    colors = ButtonDefaults.buttonColors(containerColor = c.accent, contentColor = c.textOnInk),
                    shape = RoundedCornerShape(FutoRadius.pill),
                    modifier = Modifier.fillMaxWidth().height(52.dp),
                ) {
                    Text(
                        when {
                            choosesFolder -> localization.localizedText("storage.onboarding.chooseFolder")
                            usesPickedFolder -> localization.localizedText(
                                "storage.folderPicker.use",
                                mapOf("folderName" to pickedFolder!!.displayFolder.name),
                            )
                            else -> localization.localizedText("common.actions.continue")
                        },
                        style = FutoType.body,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (onCancel != null) {
                    Spacer(Modifier.height(8.dp))
                    OutlinedButton(
                        onClick = onCancel,
                        shape = RoundedCornerShape(FutoRadius.pill),
                        border = BorderStroke(1.dp, c.border),
                        modifier = Modifier.fillMaxWidth().height(48.dp),
                    ) {
                        Text(
                            localization.localizedText("common.actions.cancel"),
                            style = FutoType.body,
                            color = c.textSecondary,
                        )
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** CURRENT from Settings on the option in use; RECOMMENDED on first run. */
@Composable
private fun badgeFor(mode: StorageMode, currentMode: StorageMode?, recommended: Boolean): String? {
    val localization = LocalLocalization.current
    return when {
        currentMode != null ->
            localization.localizedText("storage.onboarding.current").takeIf { mode == currentMode }
        recommended -> localization.localizedText("storage.onboarding.recommended")
        else -> null
    }
}

/**
 * [folder]: the Device folder in use or just picked, shown under the card with a
 * swap button ([onChangeFolder]) while the card is [selected]; otherwise just its
 * icon, part of the card.
 */
@Composable
private fun StorageOptionCard(
    title: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    badge: String?,
    selected: Boolean,
    bullets: List<String>,
    onClick: () -> Unit,
    folder: File? = null,
    onChangeFolder: () -> Unit = {},
) {
    val localization = LocalLocalization.current
    val c = FutoTheme.colors
    Surface(
        color = if (selected) c.surfaceSelected else c.surface,
        shape = RoundedCornerShape(FutoRadius.md),
        border = BorderStroke(if (selected) 2.dp else 1.dp, if (selected) c.accent else c.border),
        // The whole card is the radio button, read as one choice with its title and bullets.
        modifier = Modifier.fillMaxWidth().selectable(selected, role = Role.RadioButton, onClick = onClick),
    ) {
        Column(Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                RadioButton(
                    selected = selected,
                    onClick = null,
                    colors = RadioButtonDefaults.colors(selectedColor = c.accent, unselectedColor = c.textMuted),
                )
                Spacer(Modifier.width(4.dp))
                Icon(icon, contentDescription = null, tint = c.textSecondary, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text(title, style = FutoType.title.copy(hyphens = Hyphens.Auto), color = c.textPrimary, modifier = Modifier.weight(1f))
                badge?.let { StorageBadge(it) }
            }
            Spacer(Modifier.height(8.dp))
            bullets.forEach { line ->
                Row(modifier = Modifier.padding(start = 12.dp, top = 4.dp)) {
                    Text("•  ", style = FutoType.caption, color = c.textMuted)
                    Text(line, style = FutoType.caption, color = c.textSecondary)
                }
            }
            folder?.let {
                Spacer(Modifier.height(12.dp))
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .fillMaxWidth()
                        .alpha(if (selected) 1f else 0.5f)
                        .background(c.surfaceSunken, RoundedCornerShape(FutoRadius.md))
                        .padding(start = 12.dp, top = 4.dp, bottom = 4.dp),
                ) {
                    Icon(Icons.Filled.Folder, contentDescription = null, tint = c.textSecondary, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(it.path, style = FutoType.caption, color = c.textSecondary, modifier = Modifier.weight(1f))
                    if (selected) {
                        IconButton(onClick = onChangeFolder) {
                            Icon(
                                Icons.Filled.SwapHoriz,
                                contentDescription = localization.localizedText("storage.onboarding.changeFolder"),
                                tint = c.textPrimary,
                            )
                        }
                    } else {
                        // Not a button here: a press falls through to the card, which
                        // ripples and selects as it does anywhere else.
                        Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
                            Icon(Icons.Filled.SwapHoriz, contentDescription = null, tint = c.textPrimary)
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun StorageBadge(label: String) {
    val c = FutoTheme.colors
    Surface(color = c.success.copy(alpha = 0.16f), shape = RoundedCornerShape(FutoRadius.pill)) {
        Text(
            label,
            style = FutoType.micro,
            color = c.success,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}
