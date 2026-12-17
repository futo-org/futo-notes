package com.futo.notes.ui

import android.os.Build
import android.os.Environment
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDownward
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalizedMessage
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.storage.StorageMode
import com.futo.notes.ui.components.ConfirmDialog
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import java.io.File

/** One side of a notes-folder switch, named as the user knows it, with what it holds. */
internal data class SwitchFolder(
    val name: String,
    val location: String,
    val notes: Int,
    val folders: Int,
    val isEmpty: Boolean = false,
    val lastChanged: String? = null,
    val isAppStorage: Boolean = false,
)

/**
 * App storage by its option's name; a Device folder by its own name and its
 * path in its storage space, which is named unless it is internal storage, so
 * an SD card's Documents/Notes never reads as internal storage's.
 * [lastChangedMs]: when its notes last changed, if shown.
 */
@Composable
internal fun switchFolder(
    mode: StorageMode,
    root: File,
    notes: Int,
    folders: Int,
    isEmpty: Boolean = false,
    lastChangedMs: Long? = null,
): SwitchFolder {
    val localization = LocalLocalization.current
    val lastChanged = lastChangedMs?.let(localization::localizedRelativeTime)
    if (mode != StorageMode.DEVICE) {
        return SwitchFolder(
            name = localization.localizedText("storage.onboarding.appStorage"),
            location = localization.localizedText("settings.storage.appFolderDescription"),
            notes = notes,
            folders = folders,
            isEmpty = isEmpty,
            lastChanged = lastChanged,
            isAppStorage = true,
        )
    }
    val context = LocalContext.current
    val spaces = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) storageSpaces(context) else emptyList()
    val space = spaces.firstOrNull { root.isIn(it.root) }
    val path = segmentsUnder(root, spaces)?.joinToString("/")
    val location = when {
        space == null || path == null -> root.path
        space.root == Environment.getExternalStorageDirectory() -> path
        else -> "${space.name}/$path"
    }
    return SwitchFolder(root.name, location, notes, folders, isEmpty, lastChanged)
}

/**
 * The confirmation before a switch: the place in use, muted, above the one being
 * switched to. Opening a folder as it is copies and deletes nothing, so the
 * current folder keeps its notes. A copy into an empty place says instead, in
 * red ([copyNotice]), where the notes end up; when the copy removes them from
 * the place in use ([removesSource]), that card is red too, with a bin icon.
 * [endsSync]: a saved sync password is forgotten.
 */
@Composable
internal fun StorageSwitchDialog(
    from: SwitchFolder,
    to: SwitchFolder,
    endsSync: Boolean,
    copyNotice: LocalizedMessage?,
    removesSource: Boolean,
    onConfirm: suspend () -> Unit,
    onDismiss: () -> Unit,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    ConfirmDialog(
        title = localization.localizedText("storage.android.switchHeading", mapOf("folderName" to to.name)),
        confirmLabelKey = "common.actions.continue",
        onConfirm = onConfirm,
        onDismiss = onDismiss,
        destructive = false,
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                SwitchFolderCard(from, isCurrent = true, isRemoved = removesSource)
                Icon(
                    Icons.Filled.ArrowDownward,
                    contentDescription = null,
                    tint = c.textMuted,
                    modifier = Modifier.size(20.dp),
                )
                SwitchFolderCard(to, isCurrent = false)
            }
            if (copyNotice != null) {
                Text(
                    localization.localizedText(copyNotice.path, copyNotice.arguments),
                    style = FutoType.body,
                    color = c.danger,
                )
            } else {
                Text(
                    localization.localizedText("storage.android.switchKeepsNotes"),
                    style = FutoType.body,
                    color = c.textSecondary,
                )
            }
            if (endsSync) {
                Text(
                    localization.localizedText("storage.android.syncEnds"),
                    style = FutoType.body,
                    color = c.textSecondary,
                )
            }
        }
    }
}

@Composable
private fun SwitchFolderCard(folder: SwitchFolder, isCurrent: Boolean, isRemoved: Boolean = false) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val contents = if (folder.isEmpty) {
        localization.localizedText("notes.list.folderEmptyHeading")
    } else {
        localization.localizedText(
            "storage.android.folderContents",
            mapOf(
                "noteCount" to localization.localizedText("storage.android.noteCount", mapOf("count" to folder.notes)),
                "folderCount" to localization.localizedText("storage.android.folderCount", mapOf("count" to folder.folders)),
            ),
        )
    }
    // The folder in use is muted by colour, not opacity, so its text stays readable;
    // one a copy will empty is red instead.
    Surface(
        color = when {
            isRemoved -> c.danger.copy(alpha = 0.08f)
            isCurrent -> c.surfaceSunken
            else -> c.surfaceSelected
        },
        shape = RoundedCornerShape(FutoRadius.md),
        border = BorderStroke(
            if (isCurrent) 1.dp else 2.dp,
            when {
                isRemoved -> c.danger
                isCurrent -> c.border
                else -> c.accent
            },
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(
                when {
                    isRemoved -> Icons.Filled.Delete
                    folder.isAppStorage -> Icons.Filled.Lock
                    else -> Icons.Filled.Folder
                },
                contentDescription = null,
                tint = when {
                    isRemoved -> c.danger
                    isCurrent -> c.textMuted
                    else -> c.textAccent
                },
                modifier = Modifier.size(22.dp),
            )
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    folder.name,
                    style = FutoType.body,
                    fontWeight = FontWeight.SemiBold,
                    color = if (isCurrent) c.textSecondary else c.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(contents, style = FutoType.caption, color = c.textSecondary)
                folder.lastChanged?.let {
                    Text(
                        localization.localizedText("storage.android.lastChanged", mapOf("lastChanged" to it)),
                        style = FutoType.caption,
                        color = c.textSecondary,
                    )
                }
                // Wraps rather than truncates: either end may be what tells two folders apart.
                Text(folder.location, style = FutoType.caption, color = c.textMuted)
            }
        }
    }
}
