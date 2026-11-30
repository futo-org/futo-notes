package com.futo.notes.ui.components

import com.futo.notes.ui.theme.userText
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.futo.notes.NoteItem
import com.futo.notes.puppet.noteRowTag
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.ui.theme.FutoMotion
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType

/**
 * The note card from the design board: Paper, 1.dp hairline, signature 12.dp
 * radius, 16×15.dp padding. Row 1 title (17/600) + relative time; Row 2 snippet
 * (small/tertiary, 2 lines); Row 3 tag pills. Press → scale 0.99f.
 *
 * Backed by the FFI-derived [NoteItem] (no pin: the Rust model carries no
 * pinned flag). Long-press (when wired) opens the row actions menu
 * [list.md] — Surface's own onClick overload has no long-press, so the
 * card uses combinedClickable on the modifier instead.
 */
@OptIn(ExperimentalLayoutApi::class, ExperimentalFoundationApi::class)
@Composable
fun NoteCard(
    note: NoteItem,
    onClick: () -> Unit,
    showFolder: Boolean = false,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
    /** A folder delete just moved this note here: tinted, fading back to the card color. */
    highlighted: Boolean = false,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val interaction = remember { MutableInteractionSource() }
    val scale = pressScale(interaction, pressedScale = 0.99f)
    val localizedModifiedTime = note.modifiedMs
        .takeIf { it > 0 }
        ?.let(localization::localizedRelativeTime)
        .orEmpty()

    Surface(
        shape = RoundedCornerShape(FutoRadius.md),
        color = animateColorAsState(
            if (highlighted) MaterialTheme.colorScheme.primaryContainer else c.surface,
            tween(if (highlighted) FutoMotion.Fast else 1000),
            label = "note-arrival-tint",
        ).value,
        border = BorderStroke(1.dp, c.border),
        modifier = modifier
            .fillMaxWidth()
            .graphicsLayer { scaleX = scale; scaleY = scale }
            .clip(RoundedCornerShape(FutoRadius.md))
            .combinedClickable(
                interactionSource = interaction,
                indication = LocalIndication.current,
                onClick = onClick,
                onLongClick = onLongClick,
            )
            // On the clickable node, so the merged row carries its text and its tag.
            .testTag(noteRowTag(note.id)),
    ) {
        Column(modifier = Modifier.padding(horizontal = 16.dp, vertical = 15.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = note.title,
                    style = FutoType.title.copy(fontSize = 17.sp, fontWeight = FontWeight.SemiBold).userText(),
                    color = c.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.size(8.dp))
                Text(
                    text = localizedModifiedTime,
                    style = FutoType.caption,
                    color = c.textMuted,
                    maxLines = 1,
                )
            }

            if (showFolder && note.folder.isNotEmpty()) {
                Spacer(Modifier.height(2.dp))
                Text(note.folder, style = FutoType.caption.userText(), color = c.textMuted, maxLines = 1, modifier = Modifier.fillMaxWidth())
            }

            if (note.richPreview.isNotBlank()) {
                Spacer(Modifier.height(4.dp))
                // Rich preview: inline **bold**/*italic*/`code`/~~strike~~ render
                // as real styling and line breaks are preserved (up to 3 lines).
                // Block markdown was already rewritten to ☐/☑/• glyphs by the
                // shared Rust `make_rich_preview`. Mirrors the iOS NoteRow.
                Text(
                    text = parseInlinePreview(note.richPreview, codeColor = c.accent),
                    style = FutoType.small.userText(),
                    color = c.textTertiary,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    // Full width, so a right-to-left line sits on the card's right.
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            if (note.tags.isNotEmpty()) {
                Spacer(Modifier.height(10.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    note.tags.take(4).forEach { TagPill(it) }
                }
            }
        }
    }
}
