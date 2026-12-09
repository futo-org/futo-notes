package com.futo.notes.textfirst

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.hypot
import kotlin.math.min

/**
 * Touch: the dot is picked up where the finger holds it, or (touching elsewhere) comes to the touched cell's
 * corner and rides there, below and right of the fingertip so the finger does not hide it. It follows the
 * finger 1:1, the size snapping to its nearest corner, and on release springs onto that corner with the
 * finger's speed. The grid scrolls while the finger holds within the edge zone, so dragging toward an edge
 * keeps adding rows or columns.
 */
internal fun Modifier.tableSizeDrag(
    state: TableSizePickerState,
    grid: GridAnimation,
    metrics: GridMetrics,
    scope: CoroutineScope,
    animate: Boolean,
    onGrab: () -> Unit,
): Modifier = pointerInput(state, grid) {
    awaitEachGesture {
        val down = awaitFirstDown()
        if (state.committing) return@awaitEachGesture
        val start = down.position + grid.scroll
        val dot = grid.dotPosition
        val offset = if (hypot(start.x - dot.x, start.y - dot.y) < metrics.grabRadius) {
            onGrab()
            dot - start
        } else metrics.corner(metrics.size(start)) - start
        var finger = down.position
        val velocity = VelocityTracker()
        velocity.addPointerInputChange(down)
        fun follow() {
            val (size, drawn) = metrics.snap(finger + grid.scroll + offset, state.size)
            grid.drag(drawn)
            state.set(size.rows, size.columns)
        }
        grid.beginDrag(animate)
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
        var released = false
        try {
            while (true) {
                val event = awaitPointerEvent()
                val change = event.changes.firstOrNull { it.id == down.id } ?: break
                velocity.addPointerInputChange(change)
                if (!change.pressed) {
                    released = true
                    break
                }
                finger = change.position
                follow()
                change.consume()
            }
        } finally {
            edge.cancel()
            grid.setGrab(false)
            // Over the tracker's last ~100 ms, so the wobble of a lifting fingertip does not read as a flick.
            val v = if (released) velocity.calculateVelocity().let { Offset(it.x, it.y) } else Offset.Zero
            grid.endDrag(state.size, v, animate)
            grid.reveal()
        }
    }
}
