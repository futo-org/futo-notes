package com.futo.notes.ui

import com.futo.notes.ui.theme.userText
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.unit.dp
import com.futo.notes.NoteItem
import com.futo.notes.NotesStore
import com.futo.notes.puppet.PuppetListRows
import com.futo.notes.puppet.noteRowTag
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.ui.components.MicroLabel
import com.futo.notes.ui.components.NoteCard
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoType
import com.futo.notes.ui.theme.FutoTheme
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.debounce

/**
 * Search over the real note set through the Rust-owned local-note store.
 * Queries are debounced 100 ms; the store waits for its background keyword
 * reconciliation and returns the ranked result set.
 */
@OptIn(FlowPreview::class)
@Composable
fun SearchScreen(
    store: NotesStore,
    /** Hoisted to the navigator so the debug puppet listener reads and drives it. */
    query: String,
    onQueryChange: (String) -> Unit,
    onOpenNote: (String) -> Unit,
    onBack: () -> Unit,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    var results by remember { mutableStateOf<List<NoteItem>>(emptyList()) }
    val q = query.trim()
    val recent = store.notes.take(8)
    val listState = rememberLazyListState()
    // Both lists open with their MicroLabel item.
    PuppetListRows(listState, store, leadingItems = 1) {
        (if (q.isBlank()) recent else results).map { noteRowTag(it.id) }
    }

    val currentQuery = rememberUpdatedState(query)
    LaunchedEffect(Unit) {
        snapshotFlow { currentQuery.value.trim() to store.notes }
            .debounce(100)
            .collectLatest { (raw, notes) ->
                if (raw.isBlank()) {
                    results = emptyList()
                    return@collectLatest
                }
                val hits = store.search(raw, 50u)
                val byId = notes.associateBy { it.id }
                results = hits.mapNotNull { byId[it.noteId] }
            }
    }

    Column(modifier = Modifier.fillMaxWidth().statusBarsPadding()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 6.dp),
        ) {
            IconButton(onClick = onBack) {
                Icon(
                    Icons.AutoMirrored.Filled.ArrowBack,
                    contentDescription = localization.localizedText("common.actions.back"),
                    tint = c.textSecondary,
                )
            }
            Surface(
                color = c.surfaceSunken,
                shape = RoundedCornerShape(FutoRadius.pill),
                modifier = Modifier.weight(1f),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                ) {
                    Icon(Icons.Filled.Search, contentDescription = null, tint = c.textMuted, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(10.dp))
                    Box(Modifier.weight(1f)) {
                        if (query.isEmpty()) {
                            Text(
                                localization.localizedText("search.android.placeholder"),
                                style = FutoType.body,
                                color = c.textMuted,
                            )
                        }
                        BasicTextField(
                            value = query,
                            onValueChange = onQueryChange,
                            singleLine = true,
                            textStyle = FutoType.body.copy(color = c.textPrimary).userText(),
                            cursorBrush = SolidColor(c.accent),
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                    if (query.isNotEmpty()) {
                        Icon(
                            Icons.Filled.Close,
                            contentDescription = localization.localizedText("search.clearAccessibilityLabel"),
                            tint = c.textMuted,
                            modifier = Modifier.size(18.dp).clickable { onQueryChange("") },
                        )
                    }
                }
            }
            Spacer(Modifier.width(6.dp))
        }

        LazyColumn(
            // The window runs edge to edge, under the keyboard too: without this the list's
            // last results sit behind the keyboard and no scroll brings them out.
            modifier = Modifier.imePadding(),
            state = listState,
            contentPadding = PaddingValues(16.dp, 6.dp, 16.dp, 32.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (q.isBlank()) {
                if (recent.isNotEmpty()) {
                    item {
                        MicroLabel(
                            localization.localizedText("search.recent"),
                            Modifier.padding(start = 4.dp, top = 4.dp),
                        )
                    }
                    items(recent, key = { it.id }) { NoteCard(it, onClick = { onOpenNote(it.id) }) }
                }
            } else {
                item {
                    MicroLabel(
                        if (results.isEmpty()) {
                            localization.localizedText("search.noMatches")
                        } else {
                            localization.localizedText(
                                "search.resultCount",
                                mapOf("count" to results.size),
                            )
                        },
                        Modifier.padding(start = 4.dp, top = 4.dp),
                    )
                }
                items(results, key = { it.id }) { NoteCard(it, showFolder = true, onClick = { onOpenNote(it.id) }) }
            }
        }
    }
}
