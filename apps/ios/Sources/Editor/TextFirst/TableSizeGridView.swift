import SwiftUI
import UIKit

/// One CALayer per cell, so each can arrive, leave and change colour on its own; the handle is
/// a plain dot that stays on the selection's corner and glides to each new one.
final class TableSizeGridView: UIView {
    typealias Size = TableSizePickerView.Size
    private struct Key: Hashable { let row: Int, column: Int }
    private enum Axis { case horizontal, vertical }

    private static var knob: TableSizeTuning { .shared }
    static var cell: CGSize { CGSize(width: knob.cg("cellWidth"), height: knob.cg("cellHeight")) }
    static var gap: CGFloat { knob.cg("gap") }
    static var handleRadius: CGFloat { knob.cg("handleRadius") }
    static var inset: CGFloat { 20 }

    private(set) var selected = Size(rows: 2, columns: 2)
    private(set) var shown = Size(rows: 3, columns: 3)
    private var cells: [Key: CALayer] = [:]
    private var lit: Set<Key> = []
    private let handle = CALayer()
    private var reduceMotion: Bool { UIAccessibility.isReduceMotionEnabled }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        handle.zPosition = 10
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
        CATransaction.commit()
    }

    /// A layout knob moved: drop every cell and lay the grid out again at the new metrics.
    func rebuild() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for cell in cells.values { cell.removeFromSuperlayer() }
        cells = [:]
        lit = []
        sizeHandle()
        CATransaction.commit()
    }

    // MARK: Geometry

    private var pitch: CGSize {
        CGSize(width: Self.cell.width + Self.gap, height: Self.cell.height + Self.gap)
    }

    var contentSize: CGSize {
        CGSize(
            width: Self.inset * 2 + CGFloat(shown.columns) * pitch.width - Self.gap,
            height: Self.inset * 2 + CGFloat(shown.rows) * pitch.height - Self.gap)
    }

    /// The dot is centred on the last selected cell's bottom-right corner (as if unrounded),
    /// moved `dotInset` inward.
    var cornerCenter: CGPoint {
        let inward = Self.knob.cg("dotInset")
        return CGPoint(
            x: Self.inset + CGFloat(selected.columns) * pitch.width - Self.gap - inward,
            y: Self.inset + CGFloat(selected.rows) * pitch.height - Self.gap - inward)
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
                leave(cell, axis: key.column >= shown.columns ? .horizontal : .vertical)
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
                let delay = animate ? Double(min(distance, 8)) * Self.knob("rippleStep") : 0
                if let cell = cells[key] {
                    guard lit.contains(key) != isLit else { continue }
                    let fade = Self.fadeColors(from: cell.presentation() ?? cell, delay: delay)
                    style(cell, key: key, lit: isLit)
                    if animate { cell.add(fade, forKey: "color") }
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
        cell.cornerRadius = Self.knob.cg("cornerRadius")
        cell.borderWidth = 1
        style(cell, key: key, lit: isLit)
        layer.insertSublayer(cell, below: handle)
        cells[key] = cell
        return cell
    }

    // MARK: Arrive and leave

    private var appearStyle: Int { Int(Self.knob("appearStyle").rounded()) }

    private func appear(_ cell: CALayer, axis: Axis, delay: Double) {
        let damping = Self.knob.cg("appearDamping")
        let distance = Self.knob("slideDistance")
        switch appearStyle {
        case 0:
            let path = axis == .horizontal ? "transform.scale.x" : "transform.scale.y"
            cell.add(
                Self.spring(path, from: 0.001, to: 1, delay: delay, damping: damping),
                forKey: "appear")
            cell.add(
                Self.basic("opacity", from: 0, to: 1, duration: 0.12, delay: delay),
                forKey: "fadeIn")
        case 1:
            let path = axis == .horizontal ? "transform.translation.x" : "transform.translation.y"
            cell.add(
                Self.spring(path, from: -distance, to: 0, delay: delay, damping: damping),
                forKey: "appear")
            cell.add(
                Self.basic("opacity", from: 0, to: 1, duration: 0.2, delay: delay), forKey: "fadeIn"
            )
        default:
            cell.add(
                Self.basic("opacity", from: 0, to: 1, duration: 0.25, delay: delay),
                forKey: "fadeIn")
        }
    }

    private func leave(_ cell: CALayer, axis: Axis) {
        let out: CAAnimation
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.toValue = 0
        switch appearStyle {
        case 0:
            let fold = CABasicAnimation(
                keyPath: axis == .horizontal ? "transform.scale.x" : "transform.scale.y")
            fold.toValue = 0.001
            let group = CAAnimationGroup()
            group.animations = [fold, fade]
            out = group
        case 1:
            let slide = CABasicAnimation(
                keyPath: axis == .horizontal ? "transform.translation.x" : "transform.translation.y"
            )
            slide.toValue = -Self.knob("slideDistance")
            let group = CAAnimationGroup()
            group.animations = [slide, fade]
            out = group
        default:
            out = fade
        }
        out.duration = Self.knob("leaveDuration")
        out.speed = Float(Self.speed)
        out.timingFunction = CAMediaTimingFunction(name: .easeIn)
        out.fillMode = .forwards
        out.isRemovedOnCompletion = false
        CATransaction.begin()
        CATransaction.setCompletionBlock { cell.removeFromSuperlayer() }
        cell.add(out, forKey: "leave")
        CATransaction.commit()
    }

    // MARK: Handle

    func beginDrag() {
        guard !reduceMotion else { return }
        let grab = Self.knob.cg("grabScale")
        handle.add(
            Self.spring(
                "transform.scale", from: currentScale(handle), to: grab,
                damping: Self.knob.cg("grabDamping")), forKey: "grab")
        handle.transform = CATransform3DMakeScale(grab, grab, 1)
    }

    func endDrag() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if !reduceMotion {
            handle.add(
                Self.spring(
                    "transform.scale", from: currentScale(handle), to: 1,
                    damping: Self.knob.cg("grabDamping")), forKey: "grab")
        }
        handle.transform = CATransform3DIdentity
        CATransaction.commit()
    }

    /// The dot glides to the new corner; at the default damping it settles without overshoot.
    private func moveHandle(animated: Bool) {
        let target = cornerCenter
        if animated {
            let from = (handle.presentation() ?? handle).position
            handle.add(
                Self.spring(
                    "position", from: NSValue(cgPoint: from), to: NSValue(cgPoint: target),
                    damping: Self.knob.cg("snapDamping")), forKey: "position")
        }
        handle.position = target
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
        let step = Self.knob("entranceStep")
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
        let speed = Self.speed
        let step = Self.knob("commitStep") / speed
        let flashDuration = Self.knob("commitDuration")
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
            flash.speed = Float(speed)
            flash.beginTime = now + Double(key.row + key.column) * step
            flash.fillMode = .backwards
            cell.add(flash, forKey: "flash")
        }
        CATransaction.commit()
        let sweep = Double(selected.rows + selected.columns - 2) * step
        return sweep + flashDuration / speed + Self.knob("commitHold")
    }

    // MARK: Animation builders

    static var speed: Double { max(0.01, knob("speed")) }

    private static func spring(
        _ keyPath: String, from: Any, to: Any, delay: Double = 0, damping: CGFloat
    ) -> CASpringAnimation {
        let a = CASpringAnimation(keyPath: keyPath)
        a.fromValue = from
        a.toValue = to
        a.mass = 1
        a.stiffness = knob.cg("stiffness")
        a.damping = damping
        a.duration = a.settlingDuration
        a.speed = Float(speed)
        a.beginTime = CACurrentMediaTime() + delay / speed
        a.fillMode = .backwards
        return a
    }

    private static func basic(
        _ keyPath: String, from: Any, to: Any, duration: Double, delay: Double = 0
    ) -> CABasicAnimation {
        let a = CABasicAnimation(keyPath: keyPath)
        a.fromValue = from
        a.toValue = to
        a.duration = duration
        a.speed = Float(speed)
        a.beginTime = CACurrentMediaTime() + delay / speed
        a.fillMode = .backwards
        a.timingFunction = CAMediaTimingFunction(name: .easeOut)
        return a
    }

    private static func fadeColors(from presentation: CALayer, delay: Double) -> CAAnimationGroup {
        let bg = CABasicAnimation(keyPath: "backgroundColor")
        bg.fromValue = presentation.backgroundColor
        let border = CABasicAnimation(keyPath: "borderColor")
        border.fromValue = presentation.borderColor
        let group = CAAnimationGroup()
        group.animations = [bg, border]
        group.duration = knob("colorFade")
        group.speed = Float(speed)
        group.beginTime = CACurrentMediaTime() + delay / speed
        group.fillMode = .backwards
        return group
    }
}
