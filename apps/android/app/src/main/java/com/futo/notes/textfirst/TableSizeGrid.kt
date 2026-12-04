package com.futo.notes.textfirst

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min

/** The grid's metrics in pixels. */
internal class GridMetrics(density: Density) {
    val cellW = with(density) { TablePickerFeel.CellWidth.toPx() }
    val cellH = with(density) { TablePickerFeel.CellHeight.toPx() }
    val gap = with(density) { TablePickerFeel.Gap.toPx() }
    val inset = with(density) { TablePickerFeel.Inset.toPx() }
    val corner = with(density) { TablePickerFeel.CornerRadius.toPx() }
    val dot = with(density) { TablePickerFeel.DotRadius.toPx() }
    val hairline = with(density) { 1f * this.density }
    val grabRadius = with(density) { 36f * this.density }
    val edgeZone = with(density) { TablePickerFeel.EDGE_ZONE_DP * this.density }
    val edgeSpeed = with(density) { TablePickerFeel.EDGE_SPEED_DP * this.density }
    val pitchW get() = cellW + gap
    val pitchH get() = cellH + gap

    fun shown(size: TableSize) = TableSize(
        min(TableSize.MAX_ROWS, max(3, size.rows + 1)),
        min(TableSize.MAX_COLUMNS, max(3, size.columns + 1)),
    )

    fun content(size: TableSize): Size {
        val shown = shown(size)
        return Size(inset * 2 + shown.columns * pitchW - gap, inset * 2 + shown.rows * pitchH - gap)
    }

    /** The last selected cell's bottom-right corner, as if it were not rounded. */
    fun corner(size: TableSize) = Offset(inset + size.columns * pitchW - gap, inset + size.rows * pitchH - gap)

    fun origin(row: Int, column: Int) = Offset(inset + column * pitchW, inset + row * pitchH)

    fun size(at: Offset) = TableSize(
        (floor((at.y - inset) / pitchH).toInt() + 1).coerceIn(1, TableSize.MAX_ROWS),
        (floor((at.x - inset) / pitchW).toInt() + 1).coerceIn(1, TableSize.MAX_COLUMNS),
    )
}

private data class CellKey(val row: Int, val column: Int)

/** One cell's motion: how far it has unfolded (along [horizontal] or down) and how lit it is. */
private class CellMotion(appear: Float, lit: Float, val horizontal: Boolean) {
    val appear = Animatable(appear)
    val lit = Animatable(lit)
    var leaving = false
    var litJob: Job? = null
}

/** The cells and the dot, each animating on its own, and the scroll offset of the grid inside its viewport. */
internal class GridAnimation(private val metrics: GridMetrics, private val scope: CoroutineScope) {
    private val cells = mutableStateMapOf<CellKey, CellMotion>()
    private var shown: TableSize? = null
    private var selected = TableSize.Initial
    val dot = Animatable(Offset.Zero, Offset.VectorConverter)
    private val dotAlpha = Animatable(0f)
    val grab = Animatable(1f)
    var scroll by mutableStateOf(Offset.Zero)
    var viewport = IntSize.Zero
    var size = TableSize.Initial
        private set

    fun update(next: TableSize, animate: Boolean) {
        val first = shown == null
        val oldShown = shown ?: TableSize(0, 0)
        val newShown = metrics.shown(next)
        val previous = selected
        shown = newShown
        selected = next
        size = next
        for ((key, motion) in cells.toMap()) {
            if (motion.leaving || (key.row < newShown.rows && key.column < newShown.columns)) continue
            motion.leaving = true
            scope.launch {
                if (animate) motion.appear.animateTo(0f, tween(TablePickerFeel.LEAVE_MS, easing = FastOutLinearInEasing))
                if (cells[key] === motion) cells.remove(key)
            }
        }
        for (row in 0 until newShown.rows) for (column in 0 until newShown.columns) {
            val key = CellKey(row, column)
            val lit = row < next.rows && column < next.columns
            val target = if (lit) 1f else 0f
            val existing = cells[key]?.takeUnless { it.leaving }
            if (existing != null) {
                if (existing.lit.targetValue == target) continue
                // Colour ripples outward from where the selection's corner was.
                val distance = abs(row - (previous.rows - 1)) + abs(column - (previous.columns - 1))
                existing.litJob?.cancel()
                existing.litJob = scope.launch {
                    if (animate) {
                        delay(min(distance, 8) * TablePickerFeel.RIPPLE_MS)
                        existing.lit.animateTo(target, tween(TablePickerFeel.COLOR_MS))
                    } else existing.lit.snapTo(target)
                }
                continue
            }
            val horizontal = first || column >= oldShown.columns
            val motion = CellMotion(if (animate) 0f else 1f, target, horizontal)
            cells[key] = motion
            if (!animate) continue
            val wait = if (first) (row + column) * TablePickerFeel.ENTRANCE_STEP_MS
                else min(abs(row - (previous.rows - 1)) + abs(column - (previous.columns - 1)), 8) * TablePickerFeel.RIPPLE_MS
            scope.launch {
                delay(wait)
                motion.appear.animateTo(
                    1f, spring(dampingRatio = TablePickerFeel.APPEAR_DAMPING_RATIO, stiffness = TablePickerFeel.STIFFNESS),
                )
            }
        }
        val corner = metrics.corner(next)
        scope.launch {
            if (first || !animate) {
                dot.snapTo(corner)
                if (animate) {
                    delay((next.rows + next.columns - 1) * TablePickerFeel.ENTRANCE_STEP_MS)
                    dotAlpha.animateTo(1f, tween(200))
                } else dotAlpha.snapTo(1f)
            } else {
                dot.animateTo(
                    corner, spring(dampingRatio = TablePickerFeel.DOT_DAMPING_RATIO, stiffness = TablePickerFeel.STIFFNESS),
                )
            }
        }
        clampScroll()
    }

    fun setGrab(held: Boolean) {
        scope.launch {
            grab.animateTo(
                if (held) TablePickerFeel.GRAB_SCALE else 1f,
                spring(dampingRatio = TablePickerFeel.GRAB_DAMPING_RATIO, stiffness = TablePickerFeel.STIFFNESS),
            )
        }
    }

    fun clampScroll() {
        val content = metrics.content(selected)
        val clamped = Offset(
            scroll.x.coerceIn(0f, max(0f, content.width - viewport.width)),
            scroll.y.coerceIn(0f, max(0f, content.height - viewport.height)),
        )
        if (clamped != scroll) scroll = clamped
    }

    /** After a release: glide so the dot and the cell past it are in view. */
    fun reveal() {
        val corner = metrics.corner(selected)
        val reachX = metrics.cellW + metrics.inset
        val reachY = metrics.cellH + metrics.inset
        var target = scroll
        if (corner.x + reachX > scroll.x + viewport.width) target = target.copy(x = corner.x + reachX - viewport.width)
        if (corner.x - reachX < scroll.x) target = target.copy(x = corner.x - reachX)
        if (corner.y + reachY > scroll.y + viewport.height) target = target.copy(y = corner.y + reachY - viewport.height)
        if (corner.y - reachY < scroll.y) target = target.copy(y = corner.y - reachY)
        val content = metrics.content(selected)
        target = Offset(
            target.x.coerceIn(0f, max(0f, content.width - viewport.width)),
            target.y.coerceIn(0f, max(0f, content.height - viewport.height)),
        )
        if (target == scroll) return
        scope.launch {
            animate(Offset.VectorConverter, scroll, target, animationSpec = spring(dampingRatio = 0.85f, stiffness = 200f)) { value, _ ->
                scroll = value
            }
        }
    }

    fun draw(scope: DrawScope, accent: Color, unlitFill: Color, unlitBorder: Color, sweepMillis: Float) = with(scope) {
        translate(-scroll.x, -scroll.y) {
            val flashColor = accent.copy(alpha = 0.9f)
            for ((key, motion) in cells) {
                val appear = motion.appear.value
                if (appear <= 0.001f) continue
                val origin = metrics.origin(key.row, key.column)
                val size = if (motion.horizontal) Size(metrics.cellW * appear, metrics.cellH)
                    else Size(metrics.cellW, metrics.cellH * appear)
                val lit = motion.lit.value
                val litFill = accent.copy(alpha = if (key.row == 0) 0.38f else 0.2f)
                var fill = lerp(unlitFill, litFill, lit)
                if (sweepMillis >= 0f && key.row < selected.rows && key.column < selected.columns) {
                    fill = lerp(fill, flashColor, flash(sweepMillis - (key.row + key.column) * TablePickerFeel.COMMIT_STEP_MS))
                }
                val alpha = (appear * 8f).coerceIn(0f, 1f)
                val radius = CornerRadius(metrics.corner)
                drawRoundRect(fill, origin, size, radius, alpha = alpha)
                val inset = metrics.hairline / 2
                drawRoundRect(
                    lerp(unlitBorder, accent, lit), origin + Offset(inset, inset),
                    Size(size.width - metrics.hairline, size.height - metrics.hairline), radius,
                    style = Stroke(metrics.hairline), alpha = alpha,
                )
            }
            drawCircle(accent, metrics.dot * grab.value, dot.value, alpha = dotAlpha.value)
        }
    }

    /** The Add sweep's light on one cell, [t] ms after it reached that cell: up to full by 35%, then back. */
    private fun flash(t: Float): Float {
        if (t < 0f || t > TablePickerFeel.COMMIT_MS) return 0f
        val p = t / TablePickerFeel.COMMIT_MS
        return if (p < 0.35f) p / 0.35f else 1f - (p - 0.35f) / 0.65f
    }
}

/**
 * Touch: grab the dot where the finger lands on it (or jump to the touched cell), follow the finger, and scroll
 * while it holds within the edge zone so dragging toward an edge keeps adding rows or columns.
 */
internal fun Modifier.tableSizeDrag(
    state: TableSizePickerState,
    grid: GridAnimation,
    metrics: GridMetrics,
    scope: CoroutineScope,
): Modifier = pointerInput(state, grid) {
    awaitEachGesture {
        val down = awaitFirstDown()
        if (state.committing) return@awaitEachGesture
        val start = down.position + grid.scroll
        val corner = metrics.corner(state.size)
        val offset = if (hypot(start.x - corner.x, start.y - corner.y) < metrics.grabRadius) corner - start else Offset.Zero
        var finger = down.position
        fun follow() {
            val size = metrics.size(finger + grid.scroll + offset)
            state.set(size.rows, size.columns)
        }
        follow()
        grid.setGrab(true)
        down.consume()
        val edge = scope.launch {
            var last = withFrameNanos { it }
            while (isActive) {
                val now = withFrameNanos { it }
                val dt = min(0.05f, (now - last) / 1e9f)
                last = now
                fun speed(depth: Float) = metrics.edgeSpeed * (depth / metrics.edgeZone).coerceIn(0f, 1f)
                var dx = 0f
                var dy = 0f
                val w = grid.viewport.width.toFloat()
                val h = grid.viewport.height.toFloat()
                if (finger.x > w - metrics.edgeZone) dx = speed(finger.x - (w - metrics.edgeZone))
                if (finger.x < metrics.edgeZone) dx = -speed(metrics.edgeZone - finger.x)
                if (finger.y > h - metrics.edgeZone) dy = speed(finger.y - (h - metrics.edgeZone))
                if (finger.y < metrics.edgeZone) dy = -speed(metrics.edgeZone - finger.y)
                if (dx == 0f && dy == 0f) continue
                val before = grid.scroll
                grid.scroll = before + Offset(dx * dt, dy * dt)
                grid.clampScroll()
                if (grid.scroll != before) follow()
            }
        }
        try {
            while (true) {
                val event = awaitPointerEvent()
                val change = event.changes.firstOrNull { it.id == down.id } ?: break
                if (!change.pressed) break
                finger = change.position
                follow()
                change.consume()
            }
        } finally {
            edge.cancel()
            grid.setGrab(false)
            grid.reveal()
        }
    }
}
