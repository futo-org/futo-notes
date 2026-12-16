package com.futo.notes.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.storage.FolderRefusal
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme

/** What one line of the picker's list shows. Keyed so a scroll position survives the list changing. */
internal sealed interface PickerRow {
    val key: String

    data class Space(val space: StorageSpace) : PickerRow {
        override val key get() = "space:${space.root.path}"
    }

    data object NewFolder : PickerRow {
        override val key get() = "newFolder"
    }

    data object Loading : PickerRow {
        override val key get() = "loading"
    }

    data object Empty : PickerRow {
        override val key get() = "empty"
    }

    data class Folder(val entry: FolderEntry) : PickerRow {
        override val key get() = "folder:${entry.folder.path}"
    }
}

/**
 * One line of the bordered, rounded group a [SettingsGroup] draws, for a list that is lazy and so
 * cannot sit in one [Surface]: each line paints its own piece of the border and a divider
 * under it, and only the first and last round their corners.
 */
@Composable
internal fun Modifier.groupedRow(first: Boolean, last: Boolean): Modifier {
    val c = FutoTheme.colors
    val radius = FutoRadius.md
    val shape = RoundedCornerShape(
        topStart = if (first) radius else 0.dp,
        topEnd = if (first) radius else 0.dp,
        bottomStart = if (last) radius else 0.dp,
        bottomEnd = if (last) radius else 0.dp,
    )
    return this
        .fillMaxWidth()
        .clip(shape)
        .background(c.surface)
        .drawBehind {
            val strokeWidth = 1.dp.toPx()
            val half = strokeWidth / 2
            val r = radius.toPx()
            val d = 2 * (r - half)
            val w = size.width
            val h = size.height
            val stroke = Stroke(strokeWidth)
            val arc = Size(d, d)
            val top = if (first) r else 0f
            val bottom = if (last) h - r else h
            drawLine(c.border, Offset(half, top), Offset(half, bottom), strokeWidth)
            drawLine(c.border, Offset(w - half, top), Offset(w - half, bottom), strokeWidth)
            if (first) {
                drawLine(c.border, Offset(r, half), Offset(w - r, half), strokeWidth)
                drawArc(c.border, 180f, 90f, false, Offset(half, half), arc, style = stroke)
                drawArc(c.border, 270f, 90f, false, Offset(w - half - d, half), arc, style = stroke)
            }
            if (last) {
                drawLine(c.border, Offset(r, h - half), Offset(w - r, h - half), strokeWidth)
                drawArc(c.border, 0f, 90f, false, Offset(w - half - d, h - half - d), arc, style = stroke)
                drawArc(c.border, 90f, 90f, false, Offset(half, h - half - d), arc, style = stroke)
            }
            if (!last) {
                drawLine(c.border, Offset(16.dp.toPx(), h - half), Offset(w - 16.dp.toPx(), h - half), strokeWidth)
            }
        }
}

@Composable
internal fun FolderRow(entry: FolderEntry, isCurrent: Boolean, onOpen: () -> Unit) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val openable = entry.openable
    SettingsRow(
        title = entry.folder.name,
        subtitle = when (entry.state) {
            FolderEntryState.OPENABLE -> null
            FolderEntryState.OTHER_APPS -> localization.localizedText("storage.folderPicker.otherApps")
            FolderEntryState.UNREADABLE -> localization.localizedText("storage.folderPicker.unreadable")
        },
        titleColor = if (openable) null else c.textMuted,
        onClick = onOpen.takeIf { openable },
        modifier = if (isCurrent) Modifier.background(c.surfaceSelected) else Modifier,
        leading = {
            Icon(
                if (openable) Icons.Filled.Folder else Icons.Filled.Lock,
                contentDescription = null,
                tint = if (isCurrent) c.accent else c.textSecondary,
                modifier = Modifier.size(20.dp),
            )
        },
        trailing = if (isCurrent) {
            { StorageBadge(localization.localizedText("storage.onboarding.current")) }
        } else {
            null
        },
    )
}

internal fun refusalKey(refusal: FolderRefusal): String = when (refusal) {
    FolderRefusal.VOLUME_ROOT -> "storage.folderPicker.refusal.volumeRoot"
    FolderRefusal.ANDROID_FOLDER -> "storage.folderPicker.refusal.androidFolder"
    FolderRefusal.OTHER_APPS -> "storage.folderPicker.otherApps"
    FolderRefusal.PRODUCTION_NOTES -> "storage.folderPicker.refusal.productionNotes"
    FolderRefusal.DEVELOPMENT_NOTES -> "storage.folderPicker.refusal.developmentNotes"
    FolderRefusal.SYNCED_UNMARKED -> "storage.folderPicker.refusal.syncedUnmarked"
    FolderRefusal.NOT_WRITABLE -> "storage.folderPicker.refusal.notWritable"
}
