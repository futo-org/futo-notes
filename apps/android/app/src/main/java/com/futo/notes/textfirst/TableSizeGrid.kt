package com.futo.notes.textfirst

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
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
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.floor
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
    val lift = with(density) { 1.5f * this.density }
    val releaseSpeed = with(density) { TablePickerFeel.RELEASE_SPEED_DP * this.density }
    val landSlop = with(density) { 1f * this.density }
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

    /**
     * The size whose corner is nearest the dot, holding [current] until the dot is clearly past halfway to a
     * neighbour, so a resting or lifting finger does not flicker between two sizes. Past the first and last
     * corners the dot pulls on a rubber band; the returned offset is where it is drawn.
     */
    fun snap(dot: Offset, current: TableSize): Pair<TableSize, Offset> {
        val first = corner(TableSize(1, 1))
        val last = corner(TableSize(TableSize.MAX_ROWS, TableSize.MAX_COLUMNS))
        val drawn = Offset(rubberBand(dot.x, first.x, last.x, pitchW), rubberBand(dot.y, first.y, last.y, pitchH))
        fun index(value: Float, first: Float, pitch: Float, current: Int, max: Int): Int {
            val f = (value - first) / pitch + 1
            val n = if (abs(f - current) > 0.5f + TablePickerFeel.HYSTERESIS) Math.round(f) else current
            return n.coerceIn(1, max)
        }
        val size = TableSize(
            index(drawn.y, first.y, pitchH, current.rows, TableSize.MAX_ROWS),
            index(drawn.x, first.x, pitchW, current.columns, TableSize.MAX_COLUMNS),
        )
        return size to drawn
    }

    private fun rubberBand(x: Float, lo: Float, hi: Float, span: Float): Float {
        fun pull(d: Float) = (1f - 1f / (d * 0.55f / span + 1f)) * span
        return when {
            x < lo -> lo - pull(lo - x)
            x > hi -> hi + pull(x - hi)
            else -> x
        }
    }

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
    /** The unfold or fold under way, delay included, so a reversal cancels one still waiting to start. */
    var appearJob: Job? = null
    var litJob: Job? = null
    /** Where [lit] is headed, including a change still waiting out its ripple delay. */
    var litTarget = lit
}

/** The cells and the dot, each animating on its own, and the scroll offset of the grid inside its viewport. */
internal class GridAnimation(private val metrics: GridMetrics, private val scope: CoroutineScope) {
    private val cells = mutableStateMapOf<CellKey, CellMotion>()
    private var shown: TableSize? = null
    private var selected = TableSize.Initial
    val dot = Animatable(Offset.Zero, Offset.VectorConverter)
    private val dotAlpha = Animatable(0f)
    val grab = Animatable(1f)
    private var dragging = false
    private var dotJob: Job? = null
    /** The corner the running [dotJob] takes the dot to. */
    private var heading: Offset? = null
    var onLand: (() -> Unit)? = null
    val dotPosition: Offset get() = dot.value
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
            // Folds ripple outward from where the corner was, as unfolds do. A cell wanted back before it is gone
            // cancels this (its appear animates again), so it is not removed.
            val distance = abs(key.row - (previous.rows - 1)) + abs(key.column - (previous.columns - 1))
            motion.appearJob?.cancel()
            motion.appearJob = scope.launch {
                if (animate) {
                    delay(min(distance, 8) * TablePickerFeel.RIPPLE_MS)
                    motion.appear.animateTo(0f, tween(TablePickerFeel.LEAVE_MS, easing = FastOutSlowInEasing))
                }
                if (cells[key] === motion && motion.leaving) cells.remove(key)
            }
        }
        for (row in 0 until newShown.rows) for (column in 0 until newShown.columns) {
            val key = CellKey(row, column)
            val lit = row < next.rows && column < next.columns
            val target = if (lit) 1f else 0f
            val folding = cells[key]?.takeIf { it.leaving }
            if (folding != null) {
                // Wanted back mid-fold: unfold again from where it is.
                folding.leaving = false
                folding.appearJob?.cancel()
                folding.appearJob = scope.launch {
                    if (animate) {
                        folding.appear.animateTo(
                            1f, spring(dampingRatio = TablePickerFeel.APPEAR_DAMPING_RATIO, stiffness = TablePickerFeel.STIFFNESS),
                        )
                    } else folding.appear.snapTo(1f)
                }
            }
            val existing = cells[key]?.takeUnless { it.leaving }
            if (existing != null) {
                if (existing.litTarget == target) continue
                existing.litTarget = target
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
            motion.appearJob = scope.launch {
                delay(wait)
                motion.appear.animateTo(
                    1f, spring(dampingRatio = TablePickerFeel.APPEAR_DAMPING_RATIO, stiffness = TablePickerFeel.STIFFNESS),
                )
            }
        }
        val corner = metrics.corner(next)
        if (dragging || (heading == corner && dotJob?.isActive == true)) {
            settleScroll(animate)
            return
        }
        dotJob?.cancel()
        heading = corner
        if (first) {
            // Its own job: a grab during the entrance cancels the dot's motion, never its fade-in.
            scope.launch {
                if (animate) {
                    delay((next.rows + next.columns - 1) * TablePickerFeel.ENTRANCE_STEP_MS)
                    dotAlpha.animateTo(1f, tween(200))
                } else dotAlpha.snapTo(1f)
            }
        }
        dotJob = scope.launch {
            if (first || !animate) {
                dot.snapTo(corner)
            } else {
                dot.animateTo(
                    corner, spring(dampingRatio = TablePickerFeel.DOT_DAMPING_RATIO, stiffness = TablePickerFeel.STIFFNESS),
                )
            }
        }
        settleScroll(animate)
    }

    /** A shrinking grid can leave the view scrolled past its end: glide back rather than jump. */
    private fun settleScroll(animate: Boolean) {
        val content = scrollable()
        val target = Offset(
            scroll.x.coerceIn(0f, max(0f, content.width - viewport.width)),
            scroll.y.coerceIn(0f, max(0f, content.height - viewport.height)),
        )
        if (target == scroll) return
        if (!animate) {
            scroll = target
            return
        }
        scope.launch {
            animate(Offset.VectorConverter, scroll, target, animationSpec = spring(dampingRatio = 1f, stiffness = 300f)) { value, _ ->
                scroll = value
            }
        }
    }

    /**
     * The scrollable area while a finger is down: it only grows. Shrinking it would pull the grid out from under a
     * finger that is still, which then sits over a smaller cell, which shrinks it again: dragging back would
     * collapse the grid at once. It shrinks on release instead.
     */
    private var held: Size? = null

    private fun scrollable(): Size {
        val content = metrics.content(selected)
        val floor = held ?: return content
        val grown = Size(max(floor.width, content.width), max(floor.height, content.height))
        held = grown
        return grown
    }

    private var followTarget = Offset.Zero
    private var followVelocity = Offset.Zero

    /**
     * Grab: from here the dot follows [drag]'s point on a stiff, critically damped spring, stepped every frame. It
     * trails the finger by a frame or two, which reads as weight rather than lag, and a grab away from the dot
     * glides it to the finger.
     */
    fun beginDrag(animate: Boolean) {
        // Grabbed before its entrance fade-in: show it now.
        if (dotAlpha.targetValue < 1f || dotAlpha.value < 1f) scope.launch { dotAlpha.animateTo(1f, tween(100)) }
        dragging = true
        held = metrics.content(selected)
        heading = null
        followTarget = dot.value
        followVelocity = Offset.Zero
        val k = TablePickerFeel.FOLLOW_STIFFNESS
        val c = 2f * kotlin.math.sqrt(k)
        dotJob?.cancel()
        dotJob = scope.launch {
            var last = withFrameNanos { it }
            while (isActive) {
                val now = withFrameNanos { it }
                var remaining = min(0.05f, (now - last) / 1e9f)
                last = now
                if (!animate) {
                    dot.snapTo(followTarget)
                    continue
                }
                var p = dot.value
                var v = followVelocity
                // Small fixed steps keep the stiff spring stable at any frame rate.
                while (remaining > 0f) {
                    val dt = min(remaining, 1f / 240f)
                    remaining -= dt
                    v += ((followTarget - p) * k - v * c) * dt
                    p += v * dt
                }
                followVelocity = v
                dot.snapTo(p)
            }
        }
    }

    fun drag(point: Offset) {
        followTarget = point
    }

    /**
     * Let go: the dot settles onto [size]'s corner, keeping the speed the follow spring carried (or the finger's
     * [velocity], px/s, if it had caught up), capped so a flick does not overshoot.
     */
    fun endDrag(size: TableSize, velocity: Offset, animate: Boolean) {
        dragging = false
        held = null
        val corner = metrics.corner(size)
        heading = corner
        var start = followVelocity
        if (start.getDistance() < 1f) start = velocity
        val speed = start.getDistance()
        if (speed > metrics.releaseSpeed) start *= metrics.releaseSpeed / speed
        dotJob?.cancel()
        dotJob = scope.launch {
            var landed = false
            fun land() { if (!landed) { landed = true; onLand?.invoke() } }
            if (animate) {
                dot.animateTo(
                    corner,
                    spring(dampingRatio = TablePickerFeel.RELEASE_DAMPING_RATIO, stiffness = TablePickerFeel.STIFFNESS),
                    initialVelocity = start,
                ) { if ((value - corner).getDistance() < metrics.landSlop) land() }
            } else dot.snapTo(corner)
            land()
        }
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
        val content = scrollable()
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
        val content = scrollable()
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
            val position = dotPosition
            val held = ((grab.value - 1f) / (TablePickerFeel.GRAB_SCALE - 1f)).coerceIn(0f, 1f)
            // Lifted, like Things 3's Magic Plus: a soft shadow under the grown dot.
            if (held > 0f) {
                val r = metrics.dot * grab.value
                val drop = position + Offset(0f, metrics.lift * held)
                drawCircle(Color.Black, r + metrics.lift * 1.5f, drop, alpha = 0.06f * held * dotAlpha.value)
                drawCircle(Color.Black, r + metrics.lift * 0.6f, drop, alpha = 0.12f * held * dotAlpha.value)
            }
            drawCircle(accent, metrics.dot * grab.value, position, alpha = dotAlpha.value)
        }
    }

    /** The Add sweep's light on one cell, [t] ms after it reached that cell: up to full by 35%, then back. */
    private fun flash(t: Float): Float {
        if (t < 0f || t > TablePickerFeel.COMMIT_MS) return 0f
        val p = t / TablePickerFeel.COMMIT_MS
        return if (p < 0.35f) p / 0.35f else 1f - (p - 0.35f) / 0.65f
    }
}
