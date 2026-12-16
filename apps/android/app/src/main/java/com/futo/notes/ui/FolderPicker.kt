package com.futo.notes.ui

import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.CreateNewFolder
import androidx.compose.material.icons.filled.PhoneAndroid
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.storage.FolderRefusal
import com.futo.notes.storage.NotesStorage
import com.futo.notes.storage.canCreateFiles
import com.futo.notes.ui.components.MicroLabel
import com.futo.notes.ui.components.NewFolderDialog
import com.futo.notes.ui.components.TopBar
import com.futo.notes.ui.components.createFolderShortcut
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Browses the device's storage for the folder notes are kept in (Device
 * storage, All-files access already held). It starts at the storage spaces;
 * back goes up one folder and X leaves the whole picker. [currentFolder] is the
 * Device folder in use, marked wherever it shows and never offered again.
 * [onUse] gets the chosen folder, or null for the default one.
 */
@Composable
internal fun FolderPicker(
    currentFolder: File?,
    onUse: (chosenFolder: File?) -> Unit,
    onClose: () -> Unit,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val context = LocalContext.current
    val spaces = remember {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) storageSpaces(context) else emptyList()
    }
    val defaultFolder = remember { NotesStorage.defaultDeviceRoot(NotesStorage.isDevBuild) }
    var here by remember { mutableStateOf<File?>(null) }
    var listing by remember { mutableStateOf<FolderListing?>(null) }
    var creatingFolder by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(here) {
        val folder = here ?: return@LaunchedEffect
        listing = withContext(Dispatchers.IO) { readFolder(folder, spaces) }
    }
    // A listing still on screen from the folder just left must never decide
    // what this one offers.
    val shown = listing?.takeIf { it.folder == here }
    val space = here?.let { folder -> spaces.firstOrNull { folder.isIn(it.root) } }
    val isCurrent = currentFolder != null && here?.path == currentFolder.path
    // A failed write probe keeps Use enabled: an SD card can come back while the picker is open.
    val canUse = shown != null && !isCurrent &&
        (shown.refusal == null || shown.refusal == FolderRefusal.NOT_WRITABLE)
    val defaultIsCurrent = currentFolder?.path == defaultFolder.path

    fun up() {
        here = here?.takeUnless { folder -> spaces.any { it.root == folder } }?.parentFile
    }

    fun open(name: String) {
        val folder = here
        here = if (folder == null) {
            spaces.firstOrNull { it.name == name }?.root
                ?: throw PuppetVerbRefusal(404, "no storage space named $name on screen")
        } else {
            shown?.entries?.firstOrNull { it.folder.name == name && it.openable }?.folder
                ?: throw PuppetVerbRefusal(404, "no folder named $name that can be opened on screen")
        }
    }

    /** Makes [name] in the folder on screen and opens it, so Use picks it. */
    fun createFolder(name: String) {
        val parent = here ?: return
        creatingFolder = false
        val folder = File(parent, name)
        if (NotesStorage.isProductionFolderForDevBuild(folder)) {
            showToast(context, localization.localizedText("storage.folderPicker.refusal.productionNotes"))
            return
        }
        scope.launch {
            val made = withContext(Dispatchers.IO) {
                try {
                    folder.mkdir()
                } catch (_: SecurityException) {
                    false
                }
            }
            if (made && here == parent) here = folder
            if (!made) showToast(context, localization.localizedText("folders.errors.createFailed"))
        }
    }

    /** Uses the folder on screen once a probe file shows notes can be saved there; the probe
     *  waits until now because writing one touches the folder. False when it can't be written. */
    suspend fun use(): Boolean {
        val folder = here ?: return false
        val listed = shown ?: return false
        if (!withContext(Dispatchers.IO) { canCreateFiles(folder) }) {
            if (listing === listed) listing = listed.copy(refusal = FolderRefusal.NOT_WRITABLE)
            return false
        }
        onUse(folder)
        return true
    }

    BackHandler { if (here == null) onClose() else up() }

    PuppetVerbScope {
        listOf(
            PuppetVerb(
                "OpenPickerFolder",
                required = listOf("name"),
                controls = listOf("storage.onboarding.current"),
            ) { arguments ->
                open(arguments.getString("name"))
                mapOf("folder" to here?.path)
            },
            PuppetVerb(
                "OpenCreateFolderDialog",
                optional = listOf("name"),
                controls = listOf("folders.newFolder"),
                shortcuts = createFolderShortcut,
            ) {
                if (shown?.canCreateInside != true) throw PuppetVerbRefusal(409, "no New folder here")
                creatingFolder = true
            },
            PuppetVerb("GoUpFolder", controls = listOf("common.actions.back")) {
                if (here == null) throw PuppetVerbRefusal(409, "already at the storage spaces")
                up()
                mapOf("folder" to here?.path)
            },
            PuppetVerb(
                "UsePickerFolder",
                controls = listOf("storage.folderPicker.useThisFolder"),
            ) {
                if (!canUse) throw PuppetVerbRefusal(409, "this folder can't be used")
                val folder = here
                if (!use()) throw PuppetVerbRefusal(409, "this folder can't be written")
                mapOf("folder" to folder?.path)
            },
            PuppetVerb(
                "UseDefaultFolder",
                controls = listOf("storage.folderPicker.useDefault"),
            ) {
                if (defaultIsCurrent) throw PuppetVerbRefusal(409, "no default folder button: it is the current folder")
                onUse(null)
                mapOf("folder" to defaultFolder.path)
            },
            PuppetVerb("ClosePicker", controls = listOf("common.actions.close")) { onClose() },
        )
    }

    Scaffold(
        containerColor = c.surface,
        topBar = {
            TopBar(
                title = {
                    Column {
                        Text(
                            when {
                                here == null -> localization.localizedText("storage.folderPicker.title")
                                space != null && space.root == here -> space.name
                                else -> here!!.name
                            },
                            style = FutoType.title,
                            color = c.textPrimary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        here?.let {
                            Text(
                                it.path,
                                style = FutoType.caption,
                                color = c.textMuted,
                                maxLines = 1,
                                overflow = TextOverflow.StartEllipsis,
                            )
                        }
                    }
                },
                navigationIcon = {
                    IconButton(onClick = ::up, enabled = here != null) {
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowBack,
                            contentDescription = localization.localizedText("common.actions.back"),
                        )
                    }
                },
                actions = {
                    IconButton(onClick = onClose) {
                        Icon(
                            Icons.Filled.Close,
                            contentDescription = localization.localizedText("common.actions.close"),
                        )
                    }
                },
            )
        },
        bottomBar = {
            Column(Modifier.background(c.surface).navigationBarsPadding().padding(16.dp)) {
                val hint = when {
                    here == null -> localization.localizedText("storage.folderPicker.openSpaceFirst")
                    isCurrent -> localization.localizedText("storage.folderPicker.isCurrent")
                    else -> shown?.refusal?.let { localization.localizedText(refusalKey(it)) }
                }
                hint?.let {
                    Text(it, style = FutoType.caption, color = c.textMuted)
                    Spacer(Modifier.height(8.dp))
                }
                Button(
                    onClick = { scope.launch { use() } },
                    enabled = canUse,
                    colors = ButtonDefaults.buttonColors(containerColor = c.accent, contentColor = c.textOnInk),
                    shape = RoundedCornerShape(FutoRadius.pill),
                    modifier = Modifier.fillMaxWidth().height(52.dp),
                ) {
                    Text(
                        if (here == null || space?.root == here) {
                            localization.localizedText("storage.folderPicker.useThisFolder")
                        } else {
                            localization.localizedText("storage.folderPicker.use", mapOf("folderName" to here!!.name))
                        },
                        style = FutoType.body,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (!defaultIsCurrent) {
                    Spacer(Modifier.height(8.dp))
                    OutlinedButton(
                        onClick = { onUse(null) },
                        shape = RoundedCornerShape(FutoRadius.pill),
                        border = BorderStroke(1.dp, c.border),
                        modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text(
                                localization.localizedText("storage.folderPicker.useDefault"),
                                style = FutoType.body,
                            )
                            Text(
                                defaultFolder.path,
                                style = FutoType.caption,
                                color = c.textMuted,
                                maxLines = 1,
                                overflow = TextOverflow.StartEllipsis,
                            )
                        }
                    }
                }
            }
        },
    ) { padding ->
        val rows: List<PickerRow> = when {
            here == null -> spaces.map { PickerRow.Space(it) }
            else -> buildList {
                if (shown?.canCreateInside == true) add(PickerRow.NewFolder)
                when {
                    shown == null -> add(PickerRow.Loading)
                    shown.entries.isEmpty() -> add(PickerRow.Empty)
                    else -> shown.entries.forEach { add(PickerRow.Folder(it)) }
                }
            }
        }
        LazyColumn(
            Modifier
                .padding(padding)
                .fillMaxSize()
                .padding(horizontal = 16.dp),
        ) {
            currentFolder?.let {
                item(key = "current") {
                    Column(
                        Modifier
                            .padding(top = 8.dp)
                            .fillMaxWidth()
                            .background(c.surfaceSunken, RoundedCornerShape(FutoRadius.md))
                            .padding(12.dp),
                    ) {
                        Text(
                            localization.localizedText("storage.folderPicker.currentFolder"),
                            style = FutoType.caption,
                            fontWeight = FontWeight.SemiBold,
                            color = c.textSecondary,
                        )
                        Text(it.path, style = FutoType.caption, color = c.textMuted)
                    }
                }
            }
            item(key = "label") {
                MicroLabel(
                    localization.localizedText(
                        if (here == null) "storage.folderPicker.storageSpaces" else "storage.folderPicker.folders",
                    ),
                    Modifier.padding(start = 4.dp, top = 12.dp, bottom = 8.dp),
                )
            }
            itemsIndexed(rows, key = { _, row -> row.key }) { index, row ->
                Box(Modifier.groupedRow(first = index == 0, last = index == rows.lastIndex)) {
                    when (row) {
                        is PickerRow.Space -> SettingsRow(
                            title = row.space.name,
                            onClick = { here = row.space.root },
                            leading = { Icon(Icons.Filled.PhoneAndroid, null, tint = c.textSecondary) },
                        )
                        PickerRow.NewFolder -> SettingsRow(
                            title = localization.localizedText("folders.newFolder"),
                            titleColor = c.textAccent,
                            onClick = { creatingFolder = true },
                            leading = {
                                Icon(
                                    Icons.Filled.CreateNewFolder,
                                    contentDescription = null,
                                    tint = c.textAccent,
                                    modifier = Modifier.size(20.dp),
                                )
                            },
                        )
                        PickerRow.Loading -> SettingsRow(title = localization.localizedText("settings.storage.loading"))
                        PickerRow.Empty -> SettingsRow(title = localization.localizedText("storage.folderPicker.noFolders"))
                        is PickerRow.Folder -> FolderRow(
                            row.entry,
                            isCurrent = row.entry.folder.path == currentFolder?.path,
                        ) { here = row.entry.folder }
                    }
                }
            }
            item(key = "end") { Spacer(Modifier.height(16.dp)) }
        }
    }

    if (creatingFolder && shown != null) {
        NewFolderDialog(
            parent = "",
            siblingNames = shown.entries.map { it.folder.name },
            onCreate = ::createFolder,
            onDismiss = { creatingFolder = false },
        )
    }
}
