import SwiftUI
import UIKit

/// One CALayer per cell, so each can arrive, leave and change colour on its own. The handle is
/// a dot that lifts when grabbed, rides with the finger, and settles onto the selection's corner
/// when it lets go (after Things 3's Magic Plus).
final class TableSizeGridView: UIView {
    typealias Size = TableSizePickerView.Size
    private struct Key: Hashable { let row: Int, column: Int }
    private enum Axis { case horizontal, vertical }

    /// The picker's feel, tuned by hand on an iPhone.
    enum Feel {
        static let cellWidth: CGFloat = 52
        static let cellHeight: CGFloat = 34
        static let gap: CGFloat = 4
        static let cornerRadius: CGFloat = 6
        static let handleRadius: CGFloat = 6
        /// 0 centres the dot on the last cell's (unrounded) bottom-right corner.
        static let dotInset: CGFloat = 0
        static let stiffness: CGFloat = 320
        static let appearDamping: CGFloat = 26
        /// Grabbed, the dot lifts like Things 3's Magic Plus: bigger, with a soft shadow.
        static let grabScale: CGFloat = 1.6
        static let liftShadow: Float = 0.28
        static let grabDamping: CGFloat = 22
        /// Critically damped at this stiffness: the dot glides to a corner without overshoot.
        static let snapDamping: CGFloat = 36
        /// While dragging the dot trails the finger by a frame or two (critically damped), which
        /// reads as weight rather than lag; a grab away from the dot glides it to the finger.
        static let followStiffness: CGFloat = 1100
        static let followDamping: CGFloat = 66
        /// Letting go: damping ratio 0.8, so the dot settles onto its corner with a hint of give.
        static let releaseDamping: CGFloat = 29
        /// The finger's speed the dot keeps on release, at most; past it a flick would overshoot.
        static let releaseSpeed: CGFloat = 700
        /// A drag only changes the size once the dot is this far (in cells) past halfway to the
        /// next corner, so a resting or lifting finger does not flicker between two sizes.
        static let hysteresis: CGFloat = 0.15
        static let rippleStep: Double = 0.015
        /// As unhurried as an unfold (which settles in about a third of a second), so shrinking
        /// the grid feels like growing it in reverse.
        static let leaveDuration: Double = 0.32
        static let colorFade: Double = 0.15
        static let entranceStep: Double = 0.035
        static let commitStep: Double = 0.03
        static let commitDuration: Double = 0.35
    }
    static let cell = CGSize(width: Feel.cellWidth, height: Feel.cellHeight)
    static let gap = Feel.gap
    static let handleRadius = Feel.handleRadius
    static var inset: CGFloat { 20 }

    private(set) var selected = Size(rows: 2, columns: 2)
    private(set) var shown = Size(rows: 3, columns: 3)
    private var cells: [Key: CALayer] = [:]
    /// Cells still folding away; one wanted back before it is gone unfolds again from where it is.
    private var leaving: [Key: CALayer] = [:]
    private var lit: Set<Key> = []
    private let handle = CALayer()
    private var reduceMotion: Bool { UIAccessibility.isReduceMotionEnabled }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        handle.zPosition = 10
        handle.shadowColor = UIColor.black.cgColor
        handle.shadowOffset = CGSize(width: 0, height: 1.5)
        handle.shadowRadius = 2.5
        handle.shadowOpacity = 0
        layer.addSublayer(handle)
        sizeHandle()
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Self, _) in
            self.recolorAll()
        }
        recolorAll()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil { recolorAll() }
    }

    private func sizeHandle() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let r = Self.handleRadius
        handle.bounds = CGRect(x: 0, y: 0, width: r * 2, height: r * 2)
        handle.cornerRadius = r
        handle.shadowPath = UIBezierPath(ovalIn: handle.bounds).cgPath
        CATransaction.commit()
    }

    // MARK: Geometry

    var pitch: CGSize {
        CGSize(width: Self.cell.width + Self.gap, height: Self.cell.height + Self.gap)
    }

    var contentSize: CGSize {
        CGSize(
            width: Self.inset * 2 + CGFloat(shown.columns) * pitch.width - Self.gap,
            height: Self.inset * 2 + CGFloat(shown.rows) * pitch.height - Self.gap)
    }

    /// The dot is centred on the last selected cell's bottom-right corner (as if unrounded),
    /// moved `dotInset` inward.
    var cornerCenter: CGPoint { corner(of: selected) }

    func corner(of size: Size) -> CGPoint {
        let inward = Feel.dotInset
        return CGPoint(
            x: Self.inset + CGFloat(size.columns) * pitch.width - Self.gap - inward,
            y: Self.inset + CGFloat(size.rows) * pitch.height - Self.gap - inward)
    }

    private func origin(of key: Key) -> CGPoint {
        CGPoint(
            x: Self.inset + CGFloat(key.column) * pitch.width,
            y: Self.inset + CGFloat(key.row) * pitch.height)
    }

    func size(at point: CGPoint) -> Size {
        let column = Int(floor((point.x - Self.inset) / pitch.width)) + 1
        let row = Int(floor((point.y - Self.inset) / pitch.height)) + 1
        return .init(
            rows: min(TableSizePickerView.maxRows, max(1, row)),
            columns: min(TableSizePickerView.maxColumns, max(1, column)))
    }

    // MARK: Colors

    private var accent: UIColor { UIColor(Theme.primary).resolvedColor(with: traitCollection) }

    private func style(_ cell: CALayer, key: Key, lit isLit: Bool) {
        if isLit {
            cell.backgroundColor = accent.withAlphaComponent(key.row == 0 ? 0.38 : 0.2).cgColor
            cell.borderColor = accent.cgColor
        } else {
            cell.backgroundColor =
                UIColor.tertiarySystemFill.resolvedColor(with: traitCollection).cgColor
            cell.borderColor = UIColor.separator.resolvedColor(with: traitCollection).cgColor
        }
    }

    private func recolorAll() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (key, cell) in cells { style(cell, key: key, lit: lit.contains(key)) }
        handle.backgroundColor = accent.cgColor
        CATransaction.commit()
    }

    // MARK: Updating

    func update(shown newShown: Size, selected newSelected: Size, animated: Bool) {
        let animate = animated && !reduceMotion
        let oldShown = shown
        let previousCorner = Key(row: selected.rows - 1, column: selected.columns - 1)
        shown = newShown
        selected = newSelected
        CATransaction.begin()
        CATransaction.setDisableActions(true)

        for (key, cell) in cells where key.row >= shown.rows || key.column >= shown.columns {
            cells[key] = nil
            lit.remove(key)
            if animate {
                // Folds ripple outward from where the corner was, as unfolds do.
                let distance =
                    abs(key.row - previousCorner.row) + abs(key.column - previousCorner.column)
                leave(
                    cell, key: key, axis: key.column >= shown.columns ? .horizontal : .vertical,
                    delay: Double(min(distance, 8)) * Feel.rippleStep)
            } else {
                cell.removeFromSuperlayer()
            }
        }

        for row in 0..<shown.rows {
            for column in 0..<shown.columns {
                let key = Key(row: row, column: column)
                let isLit = row < selected.rows && column < selected.columns
                // Colour ripples outward from where the selection's corner was.
                let distance = abs(row - previousCorner.row) + abs(column - previousCorner.column)
                let delay = animate ? Double(min(distance, 8)) * Feel.rippleStep : 0
                if let cell = cells[key] {
                    guard lit.contains(key) != isLit else { continue }
                    let fade = Self.fadeColors(from: cell.presentation() ?? cell, delay: delay)
                    style(cell, key: key, lit: isLit)
                    if animate { cell.add(fade, forKey: "color") }
                } else if let cell = leaving.removeValue(forKey: key) {
                    revive(cell, key: key, lit: isLit, animate: animate)
                } else {
                    let cell = makeCell(key, lit: isLit)
                    if animate {
                        let axis: Axis = column >= oldShown.columns ? .horizontal : .vertical
                        appear(cell, axis: axis, delay: delay)
                    }
                }
                if isLit { lit.insert(key) } else { lit.remove(key) }
            }
        }
        moveHandle(animated: animate)
        CATransaction.commit()
    }

    private func makeCell(_ key: Key, lit isLit: Bool) -> CALayer {
        let cell = CALayer()
        // Anchored at the top-left, so an unfold grows out of the edge the grid grew from.
        cell.anchorPoint = .zero
        cell.bounds = CGRect(origin: .zero, size: Self.cell)
        cell.position = origin(of: key)
        cell.cornerRadius = Feel.cornerRadius
        cell.borderWidth = 1
        style(cell, key: key, lit: isLit)
        layer.insertSublayer(cell, below: handle)
        cells[key] = cell
        return cell
    }

    // MARK: Arrive and leave

    /// A new cell unfolds out of the edge the grid grew from; a removed one folds back into it.
    private func appear(_ cell: CALayer, axis: Axis, delay: Double) {
        let path = axis == .horizontal ? "transform.scale.x" : "transform.scale.y"
        cell.add(
            Self.spring(path, from: 0.001, to: 1, delay: delay, damping: Feel.appearDamping),
            forKey: "appear")
        cell.add(
            Self.basic("opacity", from: 0, to: 1, duration: 0.12, delay: delay), forKey: "fadeIn")
    }

    private func leave(_ cell: CALayer, key: Key, axis: Axis, delay: Double) {
        let path = axis == .horizontal ? "transform.scale.x" : "transform.scale.y"
        let now = cell.presentation() ?? cell
        leaving[key] = cell
        cell.setValue(path, forKey: "foldPath")
        let fold = CABasicAnimation(keyPath: path)
        fold.fromValue = now.value(forKeyPath: path)
        fold.toValue = 0.001
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = now.opacity
        fade.toValue = 0
        let out = CAAnimationGroup()
        out.animations = [fold, fade]
        out.duration = Feel.leaveDuration
        out.beginTime = CACurrentMediaTime() + delay
        // Eases in and out: a fold that starts gently and settles, not one that snaps shut.
        out.timingFunction = CAMediaTimingFunction(controlPoints: 0.4, 0, 0.2, 1)
        out.fillMode = .both
        out.isRemovedOnCompletion = false
        CATransaction.begin()
        CATransaction.setCompletionBlock { [weak self] in
            // Revived meanwhile: it is a cell again, not one leaving.
            guard let self, self.leaving[key] === cell else { return }
            self.leaving[key] = nil
            cell.removeFromSuperlayer()
        }
        cell.add(out, forKey: "leave")
        CATransaction.commit()
    }

    /// A cell wanted back mid-fold unfolds again from the scale it had reached.
    private func revive(_ cell: CALayer, key: Key, lit isLit: Bool, animate: Bool) {
        let path = (cell.value(forKey: "foldPath") as? String) ?? "transform.scale.x"
        let now = cell.presentation() ?? cell
        let scale = now.value(forKeyPath: path) ?? 1
        let opacity = now.opacity
        cell.removeAnimation(forKey: "leave")
        cells[key] = cell
        style(cell, key: key, lit: isLit)
        guard animate else { return }
        cell.add(
            Self.spring(path, from: scale, to: 1, damping: Feel.appearDamping), forKey: "appear")
        cell.add(Self.basic("opacity", from: opacity, to: 1, duration: 0.12), forKey: "fadeIn")
    }

    // MARK: Handle

    private var dragging = false
    private lazy var motion: TableSizeDotSpring = {
        let motion = TableSizeDotSpring(stiffness: Feel.stiffness, damping: Feel.snapDamping)
        motion.canRun = { [weak self] in self?.window != nil }
        motion.onMove = { [weak self] point in
            guard let self else { return }
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            self.handle.position = point
            CATransaction.commit()
        }
        return motion
    }()

    /// Fired once when a released dot lands on its corner.
    var onLand: (() -> Void)? {
        get { motion.onLand }
        set { motion.onLand = newValue }
    }

    /// Where the dot is drawn now.
    var dotPosition: CGPoint { motion.position }

    /// Grabbed, the dot lifts (grows, casts a soft shadow) and from now on follows `drag(to:)`.
    func beginDrag() {
        // Grabbed before its entrance fade-in: show it now.
        handle.removeAnimation(forKey: "fadeIn")
        dragging = true
        motion.landing = false
        motion.stiffness = Feel.followStiffness
        motion.damping = Feel.followDamping
        guard !reduceMotion else { return }
        let grab = Feel.grabScale
        handle.add(
            Self.spring(
                "transform.scale", from: currentScale(handle), to: grab,
                damping: Feel.grabDamping), forKey: "grab")
        handle.transform = CATransform3DMakeScale(grab, grab, 1)
        handle.add(
            Self.basic(
                "shadowOpacity", from: handle.presentation()?.shadowOpacity ?? 0,
                to: Feel.liftShadow, duration: 0.15), forKey: "lift")
        handle.shadowOpacity = Feel.liftShadow
    }

    /// The dot follows `point` on a stiff spring, so it moves with the finger's own speed.
    func drag(to point: CGPoint) {
        motion.retarget(point, still: reduceMotion)
    }

    /// Let go: the dot keeps the speed it had (or the finger's `velocity`, points per second,
    /// capped so a flick does not overshoot) and settles onto the selection's corner.
    func endDrag(velocity: CGPoint) {
        dragging = false
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if !reduceMotion {
            handle.add(
                Self.spring(
                    "transform.scale", from: currentScale(handle), to: 1,
                    damping: Feel.grabDamping), forKey: "grab")
            handle.add(
                Self.basic(
                    "shadowOpacity", from: handle.presentation()?.shadowOpacity ?? Feel.liftShadow,
                    to: 0, duration: 0.25), forKey: "lift")
        }
        handle.transform = CATransform3DIdentity
        handle.shadowOpacity = 0
        CATransaction.commit()
        motion.takeVelocity(fallback: velocity, cap: Feel.releaseSpeed)
        motion.stiffness = Feel.stiffness
        motion.damping = Feel.releaseDamping
        motion.landing = true
        motion.retarget(cornerCenter, still: reduceMotion)
    }

    /// Outside a drag the dot glides to each new corner without overshoot.
    private func moveHandle(animated: Bool) {
        guard !dragging else { return }
        if !motion.landing {
            motion.stiffness = Feel.stiffness
            motion.damping = Feel.snapDamping
        }
        motion.retarget(cornerCenter, still: reduceMotion)
        if !animated { motion.settle() }
    }

    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if newWindow == nil { motion.stop() }
    }

    private func currentScale(_ layer: CALayer) -> CGFloat {
        ((layer.presentation() ?? layer).value(forKeyPath: "transform.scale") as? CGFloat) ?? 1
    }

    // MARK: Set pieces

    /// The grid unrolls from the top-left corner, then the dot appears on its corner.
    func playEntrance() {
        guard !reduceMotion else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let step = Feel.entranceStep
        for (key, cell) in cells {
            appear(cell, axis: .horizontal, delay: Double(key.row + key.column) * step)
        }
        let handleDelay = Double(selected.rows + selected.columns - 1) * step
        handle.add(
            Self.basic("opacity", from: 0, to: 1, duration: 0.2, delay: handleDelay),
            forKey: "fadeIn")
        CATransaction.commit()
    }

    /// Add: light sweeps diagonally across the chosen cells. Returns how long it runs.
    func playCommit() -> TimeInterval {
        guard !reduceMotion else { return 0.05 }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let step = Feel.commitStep
        let flashDuration = Feel.commitDuration
        let now = CACurrentMediaTime()
        for key in lit {
            guard let cell = cells[key] else { continue }
            let flash = CAKeyframeAnimation(keyPath: "backgroundColor")
            flash.values = [
                cell.backgroundColor as Any, accent.withAlphaComponent(0.9).cgColor,
                cell.backgroundColor as Any,
            ]
            flash.keyTimes = [0, 0.35, 1]
            flash.duration = flashDuration
            flash.beginTime = now + Double(key.row + key.column) * step
            flash.fillMode = .backwards
            cell.add(flash, forKey: "flash")
        }
        CATransaction.commit()
        let sweep = Double(selected.rows + selected.columns - 2) * step
        return sweep + flashDuration
    }
}
