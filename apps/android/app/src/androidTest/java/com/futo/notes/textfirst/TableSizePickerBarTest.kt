package com.futo.notes.textfirst

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.ui.theme.FutoNotesTheme
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The picker's bottom bar — Cancel, the "R rows × C columns" label, Add — fits a 360 dp phone in every catalog at
 * every size: each button keeps its word on one line inside its pill, and nothing touches its neighbour. German at
 * 2 × 2 shipped with "Einfügen" wrapped and its second line clipped, and "Spalten" against the pill.
 */
class TableSizePickerBarTest {
    @get:Rule val compose = createComposeRule()

    @Test fun theBarFitsA360DpPhoneInEveryLanguageAtEverySize() {
        val state = TableSizePickerState()
        var language by mutableStateOf("en")
        compose.setContent {
            val localization = remember(language) {
                Localization.fromGeneratedCatalogs(listOf(language), language)
            }
            // The system font scale is the user's; this test is about the catalogs, so it pins the stock one.
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, fontScale = 1f),
                LocalLocalization provides localization,
            ) {
                FutoNotesTheme(darkTheme = false) {
                    Box(Modifier.width(360.dp)) {
                        TableSizePicker(state, height = 260.dp, onAdd = {}, onCancel = {})
                    }
                }
            }
        }
        val failures = mutableListOf<String>()
        for (tag in listOf("en", "de", "es", "fr", "ko", "zh-Hans")) {
            compose.runOnIdle { language = tag }
            val strings = Localization.fromGeneratedCatalogs(listOf(tag), tag)
            for ((rows, columns) in listOf(2 to 2, 12 to 10, TableSize.MAX_ROWS to TableSize.MAX_COLUMNS)) {
                compose.runOnIdle { state.set(rows, columns) }
                compose.waitForIdle()
                val where = "$tag ${rows}x$columns"
                val cancelText = strings.localizedText("common.actions.cancel")
                val addText = strings.localizedText("editor.tablePicker.add")
                val columnsWord = strings.localizedText("editor.tablePicker.columns", mapOf("count" to columns))
                val rowsWord = strings.localizedText("editor.tablePicker.rows", mapOf("count" to rows))
                val cancel = button(cancelText)
                val add = button(addText)
                val cancelLabel = text(cancelText)
                val addLabel = text(addText)
                val labelStart = text(rowsWord).boundsInRoot.left
                val labelEnd = text(columnsWord).boundsInRoot.right
                fun check(ok: Boolean, what: String) { if (!ok) failures += "$where: $what" }
                check(addLabel.textLayout().lineCount == 1, "Add '$addText' wraps to ${addLabel.textLayout().lineCount} lines")
                check(cancelLabel.textLayout().lineCount == 1, "Cancel '$cancelText' wraps to ${cancelLabel.textLayout().lineCount} lines")
                check(add.boundsInRoot.contains(addLabel.boundsInRoot), "Add's word ${addLabel.dp()} spills out of its pill ${add.dp()}")
                check(cancel.boundsInRoot.contains(cancelLabel.boundsInRoot), "Cancel's word ${cancelLabel.dp()} spills out of its button ${cancel.dp()}")
                check(labelStart >= cancel.boundsInRoot.right, "the label starts at ${labelStart.dp()} inside Cancel ${cancel.dp()}")
                val gap = (add.boundsInRoot.left - labelEnd).dp()
                check(gap >= MIN_GAP_DP, "'$columnsWord' ends ${gap}dp from Add ${add.dp()} (want ≥ $MIN_GAP_DP)")
                check(add.boundsInRoot.right <= 360.dp.px(), "Add ${add.dp()} runs past the 360 dp bar")
            }
        }
        assertTrue(failures.joinToString("\n", prefix = "the picker's bar does not fit:\n"), failures.isEmpty())
    }

    private fun button(label: String): SemanticsNode =
        compose.onNode(hasText(label) and hasClickAction()).fetchSemanticsNode()

    private fun text(label: String): SemanticsNode =
        compose.onNode(hasText(label), useUnmergedTree = true).fetchSemanticsNode()

    private fun SemanticsNode.textLayout(): TextLayoutResult {
        val results = mutableListOf<TextLayoutResult>()
        checkNotNull(config[SemanticsActions.GetTextLayoutResult].action)(results)
        return results.single()
    }

    private val density get() = compose.density.density
    private fun Float.dp(): Int = Math.round(this / density)
    private fun Dp.px(): Float = value * density
    private fun SemanticsNode.dp(): String = boundsInRoot.let { "${it.left.dp()},${it.top.dp()} ${it.width.dp()}x${it.height.dp()}dp" }
    private fun Rect.contains(other: Rect): Boolean =
        other.left >= left - 0.5f && other.top >= top - 0.5f && other.right <= right + 0.5f && other.bottom <= bottom + 0.5f

    private companion object {
        /** English has 16 dp here at the largest size; touching the pill reads as one run-on control. */
        const val MIN_GAP_DP = 8
    }
}
