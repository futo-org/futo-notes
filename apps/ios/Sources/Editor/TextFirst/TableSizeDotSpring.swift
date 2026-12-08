import QuartzCore
import UIKit

/// The table picker dot's motion: a 2-D spring stepped every frame, so a drag can hand its speed
/// to the snap that follows. `offset` is how far the dot sits from `target` (the finger's point
/// while dragging, else the selection's corner): moving the target moves the dot with it, and
/// the spring pulls the offset to zero.
final class TableSizeDotSpring: NSObject {
    private(set) var target = CGPoint.zero
    private var offset = CGVector.zero
    private(set) var velocity = CGVector.zero
    var stiffness: CGFloat
    var damping: CGFloat
    /// Set on release: `onLand` fires once when the dot reaches its corner.
    var landing = false
    var onLand: (() -> Void)?
    /// Each new position, to draw the dot at.
    var onMove: ((CGPoint) -> Void)?
    /// Whether a display link may run (the view is in a window).
    var canRun: () -> Bool = { true }
    private var link: CADisplayLink?
    private var lastTick: CFTimeInterval = 0

    init(stiffness: CGFloat, damping: CGFloat) {
        self.stiffness = stiffness
        self.damping = damping
    }

    var position: CGPoint { CGPoint(x: target.x + offset.dx, y: target.y + offset.dy) }

    /// Aim at `newTarget`, the dot staying where it is for now; `still` puts it there at once.
    func retarget(_ newTarget: CGPoint, still: Bool) {
        let here = position
        target = newTarget
        offset = CGVector(dx: here.x - newTarget.x, dy: here.y - newTarget.y)
        if still {
            offset = .zero
            velocity = .zero
        }
        onMove?(position)
        if offset != .zero || velocity != .zero { start() } else { land() }
    }

    /// The dot arrives at its target now.
    func settle() {
        offset = .zero
        velocity = .zero
        onMove?(position)
    }

    /// The spring's own speed, or `fallback` when it had caught up, capped at `cap`.
    func takeVelocity(fallback: CGPoint, cap: CGFloat) {
        if hypot(velocity.dx, velocity.dy) < 1 {
            velocity = CGVector(dx: fallback.x, dy: fallback.y)
        }
        let speed = hypot(velocity.dx, velocity.dy)
        if speed > cap {
            velocity.dx *= cap / speed
            velocity.dy *= cap / speed
        }
    }

    func stop() {
        link?.invalidate()
        link = nil
    }

    private func land() {
        guard landing else { return }
        landing = false
        onLand?()
    }

    private func start() {
        guard link == nil, canRun() else { return }
        let link = CADisplayLink(target: self, selector: #selector(step(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        self.link = link
        lastTick = CACurrentMediaTime()
    }

    @objc private func step(_ link: CADisplayLink) {
        let now = CACurrentMediaTime()
        var remaining = min(0.05, now - lastTick)
        lastTick = now
        // Small fixed steps keep the stiff follow spring stable at any frame rate.
        while remaining > 0 {
            let dt = min(remaining, 1.0 / 240)
            remaining -= dt
            let ax = -stiffness * offset.dx - damping * velocity.dx
            let ay = -stiffness * offset.dy - damping * velocity.dy
            velocity.dx += ax * dt
            velocity.dy += ay * dt
            offset.dx += velocity.dx * dt
            offset.dy += velocity.dy * dt
        }
        let near = hypot(offset.dx, offset.dy)
        if landing, near < 1 { land() }
        if near < 0.1, hypot(velocity.dx, velocity.dy) < 2 {
            offset = .zero
            velocity = .zero
            stop()
        }
        onMove?(position)
    }
}
