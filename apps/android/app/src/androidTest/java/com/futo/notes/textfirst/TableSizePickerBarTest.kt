package com.futo.notes.textfirst

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.localization.Localization
import com.futo.notes.ui.theme.FutoNotesTheme
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * The picker's bottom bar — Cancel, the "R rows × C columns" label, Add — fits a 360 dp phone in every catalog at
 * every size and every system font scale up to Android's largest: each button keeps its word on one line inside its
 * pill, nothing overlaps or touches its neighbour or leaves the bar, and the label stays readable. German at 2 × 2
 * shipped with "Einfügen" wrapped and its second line clipped, and "Spalten" against the pill; at font scale 2.0 the
 * label was then drawn at under a tenth of its size to fit between the buttons.
 */
class TableSizePickerBarTest {
    @get:Rule val compose = createComposeRule()

    @Test fun theBarFitsA360DpPhoneInEveryLanguageAtEverySizeAndFontScale() {
        val state = TableSizePickerState()
        var language by mutableStateOf("en")
        var fontScale by mutableFloatStateOf(1f)
        compose.setContent {
            val localization = remember(language) {
                Localization.fromGeneratedCatalogs(listOf(language), language)
            }
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, fontScale = fontScale),
                LocalLocalization provides localization,
            ) {
                FutoNotesTheme(darkTheme = false) {
                    Box(Modifier.width(360.dp)) {
                        TableSizePicker(state, height = PICKER_HEIGHT, onAdd = {}, onCancel = {})
                    }
                }
            }
        }
        val failures = mutableListOf<String>()
        var gridHeight: Int? = null
        for (scale in listOf(1f, 1.3f, 1.5f, 2f)) for (tag in listOf("en", "de", "es", "fr", "ko", "zh-Hans")) {
            compose.runOnIdle { language = tag; fontScale = scale }
            val strings = Localization.fromGeneratedCatalogs(listOf(tag), tag)
            for ((rows, columns) in listOf(2 to 2, 12 to 10, TableSize.MAX_ROWS to TableSize.MAX_COLUMNS)) {
                compose.runOnIdle { state.set(rows, columns) }
                compose.waitForIdle()
                val where = "$tag ${rows}x$columns at ${scale}x"
                val cancelText = strings.localizedText("common.actions.cancel")
                val addText = strings.localizedText("editor.tablePicker.add")
                val columnsWord = strings.localizedText("editor.tablePicker.columns", mapOf("count" to columns))
                val rowsWord = strings.localizedText("editor.tablePicker.rows", mapOf("count" to rows))
                val cancel = button(cancelText).boundsInRoot
                val add = button(addText).boundsInRoot
                val cancelLabel = text(cancelText)
                val addLabel = text(addText)
                val rowsLabel = text(rowsWord)
                val columnsLabel = text(columnsWord)
                val label = rowsLabel.boundsInRoot.union(columnsLabel.boundsInRoot)
                val picker = compose.onRoot().fetchSemanticsNode().boundsInRoot
                val grid = compose.onNode(hasContentDescription(strings.localizedText("editor.tablePicker.size"))).fetchSemanticsNode().boundsInRoot
                fun check(ok: Boolean, what: String) { if (!ok) failures += "$where: $what" }
                check(addLabel.textLayout().lineCount == 1, "Add '$addText' wraps to ${addLabel.textLayout().lineCount} lines")
                check(cancelLabel.textLayout().lineCount == 1, "Cancel '$cancelText' wraps to ${cancelLabel.textLayout().lineCount} lines")
                check(add.contains(addLabel.boundsInRoot), "Add's word ${addLabel.boundsInRoot.dp()} spills out of its pill ${add.dp()}")
                check(cancel.contains(cancelLabel.boundsInRoot), "Cancel's word ${cancelLabel.boundsInRoot.dp()} spills out of its button ${cancel.dp()}")
                for ((name, rect) in listOf("Cancel" to cancel, "Add" to add, "the label" to label)) {
                    check(picker.contains(rect), "$name ${rect.dp()} is cut off by the picker ${picker.dp()}")
                    check(rect.top >= grid.bottom - 0.5f, "$name ${rect.dp()} runs into the grid ${grid.dp()}")
                }
                check(!cancel.overlaps(add), "Cancel ${cancel.dp()} overlaps Add ${add.dp()}")
                check(!label.overlaps(cancel), "the label ${label.dp()} overlaps Cancel ${cancel.dp()}")
                check(!label.overlaps(add), "the label ${label.dp()} overlaps Add ${add.dp()}")
                // Beside Add on one row, the label keeps clear of the pill: touching it reads as one run-on control.
                if (label.top < add.bottom && add.top < label.bottom) {
                    val gap = (add.left - label.right).dp()
                    check(gap >= MIN_GAP_DP, "'$columnsWord' ends ${gap}dp from Add ${add.dp()} (want ≥ $MIN_GAP_DP)")
                }
                for (word in listOf(rowsLabel, columnsLabel)) {
                    val drawn = word.boundsInRoot.height / word.textLayout().size.height
                    check(drawn >= MIN_LABEL_SCALE, "the label is drawn at ${"%.2f".format(drawn)} of its size (want ≥ $MIN_LABEL_SCALE)")
                }
                // A taller bar makes the picker taller: the grid keeps the height it has at the stock size.
                val height = grid.height.dp()
                if (gridHeight == null) gridHeight = height
                check(height == gridHeight, "the grid is ${height}dp tall (${gridHeight}dp at the stock size)")
            }
        }
        assertTrue(failures.joinToString("\n", prefix = "the picker's bar does not fit (${failures.size}):\n"), failures.isEmpty())
    }

    private fun button(label: String): SemanticsNode =
        compose.onNode(hasText(label) and hasClickAction()).fetchSemanticsNode()

    /** The label as drawn: the bar also measures, but never places, a 40 × 20 label to lay itself out for. */
    private fun text(label: String): SemanticsNode =
        compose.onAllNodes(hasText(label), useUnmergedTree = true).fetchSemanticsNodes().single { it.layoutInfo.isPlaced }

    private fun SemanticsNode.textLayout(): TextLayoutResult {
        val results = mutableListOf<TextLayoutResult>()
        checkNotNull(config[SemanticsActions.GetTextLayoutResult].action)(results)
        return results.single()
    }

    private val density get() = compose.density.density
    private fun Float.dp(): Int = Math.round(this / density)
    private fun Rect.dp(): String = "${left.dp()},${top.dp()} ${width.dp()}x${height.dp()}dp"
    private fun Rect.contains(other: Rect): Boolean =
        other.left >= left - 0.5f && other.top >= top - 0.5f && other.right <= right + 0.5f && other.bottom <= bottom + 0.5f
    private fun Rect.union(other: Rect) = Rect(minOf(left, other.left), minOf(top, other.top), maxOf(right, other.right), maxOf(bottom, other.bottom))
    private fun Rect.overlaps(other: Rect): Boolean =
        left < other.right - 0.5f && other.left < right - 0.5f && top < other.bottom - 0.5f && other.top < bottom - 0.5f

    private companion object {
        val PICKER_HEIGHT = 260.dp
        /** English has 16 dp here at the largest size; touching the pill reads as one run-on control. */
        const val MIN_GAP_DP = 8
        /** The label is laid out to be read: never drawn smaller than this share of its size. */
        const val MIN_LABEL_SCALE = 0.85f
    }
}
