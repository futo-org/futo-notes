package com.futo.notes.textfirst

import android.provider.Settings
import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DividerDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.SubcomposeLayout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbScope
import kotlinx.coroutines.launch

/** A table's size as the picker chooses it: [rows] counts the header row. */
internal data class TableSize(val rows: Int, val columns: Int) {
    companion object {
        const val MAX_ROWS = 40
        const val MAX_COLUMNS = 20
        val Initial = TableSize(2, 2)
    }
}

/**
 * The picker's chosen size, held outside it so the toolbar slot's puppet verbs can set it and read it. Every
 * change goes through [set], which clamps it and ticks the haptics.
 */
internal class TableSizePickerState {
    var size by mutableStateOf(TableSize.Initial)
        private set
    /** Set while Add's sweep runs: the grid takes no more touches and Add no more taps. */
    var committing by mutableStateOf(false)
    internal var onChange: ((old: TableSize, new: TableSize) -> Unit)? = null

    fun set(rows: Int, columns: Int) {
        val next = TableSize(rows.coerceIn(1, TableSize.MAX_ROWS), columns.coerceIn(1, TableSize.MAX_COLUMNS))
        if (next == size) return
        val old = size
        size = next
        onChange?.invoke(old, next)
    }

    fun reset() {
        size = TableSize.Initial
        committing = false
    }
}

/**
 * The Table button's size picker, in the keyboard's place under the toolbar: a grid with the chosen size lit
 * and a dot on its last cell's corner. Drag the dot (or touch anywhere on the grid) to resize; the grid shows
 * a row and a column past the selection and scrolls while the finger holds near its edge. The iOS picker
 * (TableSizePicker.swift) is the same design; its feel constants are mirrored in [TablePickerFeel].
 * [height] is the picker's height with its one-row footer; a footer stacked for large text adds to it.
 */
@Composable
internal fun TableSizePicker(
    state: TableSizePickerState,
    height: Dp,
    onAdd: (TableSize) -> Unit,
    onCancel: () -> Unit,
) {
    val view = LocalView.current
    val context = LocalContext.current
    val reduceMotion = remember {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    }
    val scope = rememberCoroutineScope()
    val accent = MaterialTheme.colorScheme.primary
    LaunchedEffect(state) {
        state.onChange = { old, new ->
            val wall = (new.columns == TableSize.MAX_COLUMNS && old.columns < TableSize.MAX_COLUMNS) ||
                (new.rows == TableSize.MAX_ROWS && old.rows < TableSize.MAX_ROWS)
            view.performHapticFeedback(
                if (wall) HapticFeedbackConstants.LONG_PRESS else HapticFeedbackConstants.CLOCK_TICK,
            )
        }
    }
    val sweep = remember { Animatable(-1f) }
    fun commit() {
        if (state.committing) return
        state.committing = true
        view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
        val size = state.size
        scope.launch {
            if (!reduceMotion) {
                val total = TablePickerFeel.sweepMillis(size)
                sweep.snapTo(0f)
                sweep.animateTo(total.toFloat(), tween(total, easing = LinearEasing))
            }
            onAdd(size)
        }
    }

    PuppetVerbScope {
        if (state.committing) emptyList() else listOf(
            // The grid is one gesture surface with no control per cell: this sets what a drag would.
            PuppetVerb("SetTableSize", required = listOf("rows", "columns"), integers = listOf("rows", "columns")) { arguments ->
                state.set(arguments.getInt("rows"), arguments.getInt("columns"))
                mapOf("rows" to state.size.rows, "columns" to state.size.columns)
            },
            PuppetVerb("AddTable", controls = listOf("editor.tablePicker.add")) { commit() },
            PuppetVerb("CancelTablePicker", controls = listOf("common.actions.cancel")) { onCancel() },
        )
    }
    val localization = LocalLocalization.current
    // The grid keeps the keyboard's height; a footer taller than its one row makes the picker taller instead.
    Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background)) {
        TableSizeGrid(
            state = state,
            accent = accent,
            reduceMotion = reduceMotion,
            sweepMillis = { sweep.value },
            modifier = Modifier.height(height - FOOTER_ROW - DividerDefaults.Thickness).fillMaxWidth(),
        )
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        PickerFooter(
            cancel = {
                TextButton(onClick = onCancel, enabled = !state.committing) {
                    Text(
                        localization.localizedText("common.actions.cancel"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                    )
                }
            },
            add = {
                val press = remember { MutableInteractionSource() }
                val pressed by press.collectIsPressedAsState()
                val bounce by animateFloatAsState(
                    if (pressed) 0.9f else 1f,
                    if (pressed) tween(120) else spring(dampingRatio = 0.45f, stiffness = 500f),
                    label = "addBounce",
                )
                Button(
                    onClick = ::commit,
                    enabled = !state.committing,
                    interactionSource = press,
                    shape = CircleShape,
                    colors = ButtonDefaults.buttonColors(containerColor = accent),
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
                    modifier = Modifier.graphicsLayer { scaleX = bounce; scaleY = bounce },
                ) { Text(localization.localizedText("editor.tablePicker.add"), maxLines = 1) }
            },
            label = { twoLines -> SizeLabel(state.size, accent, twoLines) },
            widest = { twoLines ->
                Box(Modifier.clearAndSetSemantics {}) {
                    SizeLabel(TableSize(TableSize.MAX_ROWS, TableSize.MAX_COLUMNS), accent, twoLines)
                }
            },
        )
    }
}

/** The footer's one row, as tall as it always was; a stacked footer has one of these per line of buttons. */
private val FOOTER_ROW = 56.dp

/** A label too wide for the picker even on two lines is drawn smaller to fit, but never below this share of its size. */
private const val MIN_LABEL_SCALE = 0.85f

/**
 * Cancel, the size label and Add, laid out for the widest label (40 × 20, in this language at this text size) so a
 * drag never reflows it. One row while that label fits between the buttons, as at the stock size (Cancel's own
 * padding parts it from the label; Add's is trimmed). Else the label goes above the buttons, on two lines when one is
 * wider than the picker, and Cancel goes above Add once the two do not fit side by side (text-size.md: at large sizes
 * rows stack rather than clip). Only a label too wide even then is drawn smaller, never below [MIN_LABEL_SCALE].
 */
@Composable
private fun PickerFooter(
    cancel: @Composable () -> Unit,
    add: @Composable () -> Unit,
    label: @Composable (twoLines: Boolean) -> Unit,
    widest: @Composable (twoLines: Boolean) -> Unit,
) {
    SubcomposeLayout(Modifier.fillMaxWidth().padding(horizontal = 8.dp)) { constraints ->
        val width = constraints.maxWidth
        val free = Constraints()
        val gap = 8.dp.roundToPx()
        val row = FOOTER_ROW.roundToPx()
        val c = subcompose("cancel", cancel).single().measure(free)
        val a = subcompose("add", add).single().measure(free)
        val oneLine = subcompose("widest") { widest(false) }.single().measure(free)
        // The label's room on the one row: between the buttons, short of Add by a gap.
        val between = width - c.width - a.width - gap
        val inRow = oneLine.width <= between
        val twoLines = !inRow && oneLine.width > width
        val l = subcompose("label") { label(twoLines) }.single().measure(free)
        fun Placeable.PlacementScope.placeLabel(x: Int, y: Int, room: Int) {
            val scale = if (l.width > room) maxOf(room.toFloat() / l.width, MIN_LABEL_SCALE) else 1f
            // The layer scales about the content's centre, so centring the unscaled content centres the drawn label.
            l.placeWithLayer(x + (room - l.width) / 2, y) { scaleX = scale; scaleY = scale }
        }
        if (inRow) {
            val h = maxOf(row, c.height, a.height, l.height)
            return@SubcomposeLayout layout(width, h) {
                c.place(0, (h - c.height) / 2)
                placeLabel(c.width, (h - l.height) / 2, between)
                a.place(width - a.width, (h - a.height) / 2)
            }
        }
        val widestHeight = if (twoLines) subcompose("widest2") { widest(true) }.single().measure(free).height else oneLine.height
        val labelHeight = maxOf(widestHeight, l.height) + gap
        val sideBySide = c.width + gap + a.width <= width
        val cancelRow = maxOf(row, c.height)
        val addRow = maxOf(row, a.height)
        val buttons = if (sideBySide) maxOf(cancelRow, addRow) else cancelRow + addRow
        layout(width, labelHeight + buttons) {
            placeLabel(0, gap + (labelHeight - gap - l.height) / 2, width)
            if (sideBySide) {
                c.place(0, labelHeight + (buttons - c.height) / 2)
                a.place(width - a.width, labelHeight + (buttons - a.height) / 2)
            } else {
                c.place((width - c.width) / 2, labelHeight + (cancelRow - c.height) / 2)
                a.place((width - a.width) / 2, labelHeight + cancelRow + (addRow - a.height) / 2)
            }
        }
    }
}

/** "3 rows × 4 columns", each number rolling up or down to its new value; [twoLines] puts the columns under the rows. */
@Composable
private fun SizeLabel(size: TableSize, accent: androidx.compose.ui.graphics.Color, twoLines: Boolean = false) {
    val localization = LocalLocalization.current
    val rows = @Composable {
        RollingNumber(size.rows, accent)
        Text(localization.localizedText("editor.tablePicker.rows", mapOf("count" to size.rows)), fontWeight = FontWeight.SemiBold)
        Text("×", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    val columns = @Composable {
        RollingNumber(size.columns, accent)
        Text(
            localization.localizedText("editor.tablePicker.columns", mapOf("count" to size.columns)),
            fontWeight = FontWeight.SemiBold,
        )
    }
    val spaced = Arrangement.spacedBy(4.dp)
    if (twoLines) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = spaced) { rows() }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = spaced) { columns() }
        }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = spaced) { rows(); columns() }
    }
}

@Composable
private fun RollingNumber(value: Int, accent: androidx.compose.ui.graphics.Color) {
    AnimatedContent(
        targetState = value,
        transitionSpec = {
            val up = targetState > initialState
            (slideInVertically(tween(TablePickerFeel.LABEL_MS)) { if (up) it else -it } + fadeIn(tween(TablePickerFeel.LABEL_MS)))
                .togetherWith(
                    slideOutVertically(tween(TablePickerFeel.LABEL_MS)) { if (up) -it else it } +
                        fadeOut(tween(TablePickerFeel.LABEL_MS)),
                )
                .using(SizeTransform(clip = false))
        },
        label = "rollingNumber",
    ) { Text("$it", color = accent, fontWeight = FontWeight.SemiBold) }
}

@Composable
private fun TableSizeGrid(
    state: TableSizePickerState,
    accent: androidx.compose.ui.graphics.Color,
    reduceMotion: Boolean,
    sweepMillis: () -> Float,
    modifier: Modifier,
) {
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val metrics = remember(density) { GridMetrics(density) }
    val grid = remember(metrics) { GridAnimation(metrics, scope) }
    var viewport by remember { mutableStateOf(IntSize.Zero) }
    val unlitFill = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f)
    val unlitBorder = MaterialTheme.colorScheme.outlineVariant

    val view = LocalView.current
    LaunchedEffect(grid) {
        grid.onLand = { view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP) }
    }
    LaunchedEffect(state.size) { grid.update(state.size, animate = !reduceMotion) }

    val localization = LocalLocalization.current
    // One drag surface: to TalkBack a single "Table size" with the size as its state and actions to add or remove a
    // row or a column, clamped as a drag is.
    val size = state.size
    val spoken = "${size.rows} " + localization.localizedText("editor.tablePicker.rows", mapOf("count" to size.rows)) +
        ", ${size.columns} " + localization.localizedText("editor.tablePicker.columns", mapOf("count" to size.columns))
    fun action(key: String, rows: Int, columns: Int) = CustomAccessibilityAction(localization.localizedText(key)) {
        if (!state.committing) state.set(state.size.rows + rows, state.size.columns + columns)
        !state.committing
    }
    Box(
        modifier
            .semantics {
                contentDescription = localization.localizedText("editor.tablePicker.size")
                stateDescription = spoken
                customActions = listOf(
                    action("editor.tablePicker.addRow", 1, 0),
                    action("editor.tablePicker.removeRow", -1, 0),
                    action("editor.tablePicker.addColumn", 0, 1),
                    action("editor.tablePicker.removeColumn", 0, -1),
                )
            }
            .clipToBounds()
            .onSizeChanged { viewport = it; grid.viewport = it }
            .tableSizeDrag(state, grid, metrics, scope, animate = !reduceMotion) {
                view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            grid.draw(this, accent, unlitFill, unlitBorder, sweepMillis())
        }
    }
}

/** The picker's feel, tuned by hand on an iPhone and shared in spirit with iOS's `Feel`. */
internal object TablePickerFeel {
    val CellWidth = 52.dp
    val CellHeight = 34.dp
    val Gap = 4.dp
    val Inset = 20.dp
    val CornerRadius = 6.dp
    val DotRadius = 6.dp
    /** Grabbed, the dot lifts like Things 3's Magic Plus: bigger, with a soft shadow. */
    const val GRAB_SCALE = 1.6f
    /** Spring stiffness, in the same units as Core Animation's (mass 1). */
    const val STIFFNESS = 320f
    /** iOS damping 26 at stiffness 320. */
    const val APPEAR_DAMPING_RATIO = 0.73f
    /** iOS damping 22: a little give when the dot is grabbed and let go. */
    const val GRAB_DAMPING_RATIO = 0.61f
    /** Critically damped: the dot glides to each corner without overshoot. */
    const val DOT_DAMPING_RATIO = 1f
    /** iOS damping 29: the released dot settles onto its corner with a hint of give. */
    const val RELEASE_DAMPING_RATIO = 0.8f
    /** The dot trails the finger on this spring (critically damped), a frame or two behind. */
    const val FOLLOW_STIFFNESS = 1100f
    /** The finger's speed the dot keeps on release, at most. */
    const val RELEASE_SPEED_DP = 700f
    /** A drag changes the size only once the dot is this far (in cells) past halfway to the next corner. */
    const val HYSTERESIS = 0.15f

    const val RIPPLE_MS = 15L
    const val COLOR_MS = 150
    /** As unhurried as an unfold, so shrinking the grid feels like growing it in reverse. */
    const val LEAVE_MS = 320
    const val ENTRANCE_STEP_MS = 35L
    const val COMMIT_STEP_MS = 30
    const val COMMIT_MS = 350
    const val LABEL_MS = 250
    /** Points per second the grid scrolls with the finger held at its edge (about 4 columns). */
    const val EDGE_SPEED_DP = 220f
    const val EDGE_ZONE_DP = 50f

    fun sweepMillis(size: TableSize) = (size.rows + size.columns - 2) * COMMIT_STEP_MS + COMMIT_MS
}
