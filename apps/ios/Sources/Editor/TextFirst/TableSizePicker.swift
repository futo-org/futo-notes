import SwiftUI
import UIKit

/// The Table button's size picker. It stands in for the keyboard (the text view's
/// `inputView`) on iPhone and opens in a popover on iPad (`TableSizePopoverController`): a grid of cells with the chosen size lit and a handle on its bottom-right
/// corner. Drag the handle (or anywhere on the grid) to resize: the handle rides with the
/// finger and springs onto the nearest corner on release. The grid grows one row and column
/// past the selection and scrolls when the finger nears its edge.
final class TableSizePickerView: UIInputView {
    struct Size: Equatable {
        var rows: Int
        var columns: Int
    }

    static let maxRows = 40
    static let maxColumns = 20
    /// Points per second the grid scrolls with the finger held at its edge (about 4 columns).
    static let edgeSpeed: CGFloat = 220

    /// nil = cancelled. `fromWindow` is true when the picker is already leaving (the keyboard
    /// went away under it, or the editor or a tap outside closed its popover): nothing to close.
    var onFinish: ((Size?, _ fromWindow: Bool) -> Void)?
    /// The picker's height changed (a footer taller than one row): its popover follows.
    var onHeightChange: (() -> Void)?

    private let scroll = UIScrollView()
    private let grid = TableSizeGridView()
    private let labelModel = TableSizeLabelModel()
    private let localization: Localization
    private lazy var labelHost = UIHostingController(
        rootView: TableSizeLabel(model: labelModel, localization: localization))
    private let addButton = UIButton(configuration: .filled())
    private let cancelButton = UIButton(configuration: .plain())
    private lazy var footer = TableSizePickerFooter(
        cancel: cancelButton, label: labelHost.view, add: addButton, labelModel: labelModel,
        localization: localization)
    private let haptics = UISelectionFeedbackGenerator()
    private let thud = UIImpactFeedbackGenerator(style: .rigid)
    private let pickup = UIImpactFeedbackGenerator(style: .light)
    private let click = UIImpactFeedbackGenerator(style: .soft)
    private var finished = false
    private var committing = false
    private var entered = false

    private var size = Size(rows: 2, columns: 2) {
        didSet {
            guard size != oldValue else { return }
            let hitWall =
                (size.columns == Self.maxColumns && oldValue.columns < Self.maxColumns)
                || (size.rows == Self.maxRows && oldValue.rows < Self.maxRows)
            if hitWall { thud.impactOccurred(intensity: 0.8) } else { haptics.selectionChanged() }
            refresh(animated: true)
            scroll.accessibilityValue = spokenSize
        }
    }

    // Drag state
    private var handleOffset = CGPoint.zero
    private var fingerInScroll: CGPoint?
    /// Recent finger positions (in the window) for the release velocity.
    private var samples: [(point: CGPoint, time: CFTimeInterval)] = []
    private var link: CADisplayLink?
    private var lastTick: CFTimeInterval = 0

    init(localization: Localization) {
        self.localization = localization
        super.init(frame: CGRect(x: 0, y: 0, width: 0, height: 300), inputViewStyle: .default)
        autoresizingMask = [.flexibleWidth, .flexibleHeight]
        allowsSelfSizing = true
        backgroundColor = UIColor(Theme.background)

        scroll.isScrollEnabled = false
        scroll.showsHorizontalScrollIndicator = true
        scroll.showsVerticalScrollIndicator = true
        scroll.clipsToBounds = true
        scroll.addSubview(grid)

        let press = UILongPressGestureRecognizer(target: self, action: #selector(press(_:)))
        press.minimumPressDuration = 0
        press.allowableMovement = .greatestFiniteMagnitude
        scroll.addGestureRecognizer(press)

        labelHost.view.backgroundColor = .clear
        labelHost.sizingOptions = .intrinsicContentSize
        labelHost.safeAreaRegions = []

        var add = addButton.configuration!
        add.title = localization.localizedText("editor.tablePicker.add")
        add.baseBackgroundColor = UIColor(Theme.primary)
        add.cornerStyle = .capsule
        addButton.configuration = add
        addButton.addAction(UIAction { [weak self] _ in self?.commit() }, for: .touchUpInside)
        addButton.accessibilityIdentifier = "table-picker-add"
        Self.addPressBounce(to: addButton)

        var cancel = cancelButton.configuration!
        cancel.title = localization.localizedText("common.actions.cancel")
        cancel.baseForegroundColor = .secondaryLabel
        cancelButton.configuration = cancel
        cancelButton.addAction(UIAction { [weak self] _ in self?.finish(nil) }, for: .touchUpInside)

        footer.onHeightChange = { [weak self] in
            self?.invalidateIntrinsicContentSize()
            self?.onHeightChange?()
        }

        let separator = UIView()
        separator.backgroundColor = .separator

        for view in [scroll, separator, footer] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        let guide = safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            scroll.leadingAnchor.constraint(equalTo: guide.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: guide.trailingAnchor),
            separator.topAnchor.constraint(equalTo: scroll.bottomAnchor),
            separator.leadingAnchor.constraint(equalTo: leadingAnchor),
            separator.trailingAnchor.constraint(equalTo: trailingAnchor),
            separator.heightAnchor.constraint(equalToConstant: 1 / UIScreen.main.scale),
            footer.topAnchor.constraint(equalTo: separator.bottomAnchor, constant: 8),
            footer.leadingAnchor.constraint(equalTo: guide.leadingAnchor, constant: 12),
            footer.trailingAnchor.constraint(equalTo: guide.trailingAnchor, constant: -12),
            footer.bottomAnchor.constraint(equalTo: guide.bottomAnchor, constant: -6),
        ])
        setUpAccessibility()
        haptics.prepare()
        grid.onLand = { [weak self] in self?.click.impactOccurred(intensity: 0.8) }
        refresh(animated: false)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    /// The grid keeps its height: a footer taller than one row makes the picker taller.
    override var intrinsicContentSize: CGSize {
        CGSize(
            width: UIView.noIntrinsicMetric,
            height: 300 + footer.height - TableSizePickerFooter.rowHeight)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil, !entered else { return }
        entered = true
        grid.playEntrance()
        PuppetVerbs.shared.register(puppetToken) { [weak self] in self?.puppetVerbs() ?? [] }
    }

    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if newWindow == nil { PuppetVerbs.shared.unregister(puppetToken) }
        if newWindow == nil { leave() }
    }

    /// The picker is going away without Add or Cancel (the keyboard or its popover leaving):
    /// cancelled, and any Add still animating never inserts.
    func leave() {
        guard !finished else { return }
        finished = true
        stopLink()
        onFinish?(nil, true)
    }

    let puppetToken = UUID()
    var currentSize: Size { size }
    /// Neither adding nor gone: the picker still takes a size, Add and Cancel.
    var isAccepting: Bool { !committing && !finished }

    /// Clamped to the grid's limits, as a drag is.
    func setSize(rows: Int, columns: Int) {
        guard isAccepting else { return }
        size = Size(
            rows: min(Self.maxRows, max(1, rows)), columns: min(Self.maxColumns, max(1, columns)))
    }

    func commitFromVerb() { commit() }
    func cancelFromVerb() { finish(nil) }

    private func finish(_ size: Size?) {
        guard !finished else { return }
        finished = true
        stopLink()
        onFinish?(size, false)
    }

    /// Add: a wave of light runs across the chosen cells, then the table goes in.
    private func commit() {
        guard !committing, !finished else { return }
        committing = true
        isUserInteractionEnabled = false
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        let duration = grid.playCommit()
        DispatchQueue.main.asyncAfter(deadline: .now() + duration) { [weak self] in
            guard let self else { return }
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            self.finish(self.size)
        }
    }

    private func refresh(animated: Bool) {
        let shown = Size(
            rows: min(Self.maxRows, max(3, size.rows + 1)),
            columns: min(Self.maxColumns, max(3, size.columns + 1)))
        grid.update(shown: shown, selected: size, animated: animated)
        var content = grid.contentSize
        // Under a finger the scrollable area only grows. Shrinking it would pull the grid out from
        // under a finger that is still, which then sits over a smaller cell, which shrinks it
        // again: dragging back would collapse the grid at once. It shrinks on release instead.
        if fingerInScroll != nil {
            content.width = max(content.width, scroll.contentSize.width)
            content.height = max(content.height, scroll.contentSize.height)
        }
        grid.frame = CGRect(origin: .zero, size: content)
        scroll.contentSize = content
        clampOffset()
        if animated {
            withAnimation(.snappy(duration: 0.25)) {
                labelModel.size = size
            }
        } else {
            labelModel.size = size
        }
    }

    private func clampOffset() {
        let maxX = max(0, scroll.contentSize.width - scroll.bounds.width)
        let maxY = max(0, scroll.contentSize.height - scroll.bounds.height)
        let offset = CGPoint(
            x: min(max(0, scroll.contentOffset.x), maxX),
            y: min(max(0, scroll.contentOffset.y), maxY))
        if offset != scroll.contentOffset { scroll.contentOffset = offset }
    }

    private static func addPressBounce(to button: UIButton) {
        button.addAction(
            UIAction { action in
                guard let view = action.sender as? UIView else { return }
                UIView.animate(withDuration: 0.12) {
                    view.transform = CGAffineTransform(scaleX: 0.9, y: 0.9)
                }
            }, for: [.touchDown, .touchDragEnter])
        button.addAction(
            UIAction { action in
                guard let view = action.sender as? UIView else { return }
                UIView.animate(
                    withDuration: 0.45, delay: 0, usingSpringWithDamping: 0.45,
                    initialSpringVelocity: 6
                ) { view.transform = .identity }
            }, for: [.touchUpInside, .touchUpOutside, .touchDragExit, .touchCancel])
    }

    // MARK: Dragging

    @objc private func press(_ gesture: UILongPressGestureRecognizer) {
        let inScroll = gesture.location(in: scroll)
        let inGrid = gesture.location(in: grid)
        switch gesture.state {
        case .began:
            let dot = grid.dotPosition
            // On the dot, it is picked up where the finger holds it. Elsewhere the dot comes to
            // the touched cell's corner and rides there, below and right of the fingertip, so
            // the finger does not hide it.
            if hypot(inGrid.x - dot.x, inGrid.y - dot.y) < 36 {
                handleOffset = CGPoint(x: dot.x - inGrid.x, y: dot.y - inGrid.y)
                pickup.impactOccurred(intensity: 0.6)
            } else {
                let corner = grid.corner(of: grid.size(at: inGrid))
                handleOffset = CGPoint(x: corner.x - inGrid.x, y: corner.y - inGrid.y)
            }
            click.prepare()
            samples = []
            record(gesture)
            grid.beginDrag()
            fingerInScroll = inScroll
            update(fromGridPoint: inGrid)
            startLink()
        case .changed:
            record(gesture)
            fingerInScroll = inScroll
            update(fromGridPoint: inGrid)
        default:
            fingerInScroll = nil
            stopLink()
            grid.endDrag(velocity: gesture.state == .ended ? releaseVelocity() : .zero)
            // The area held while dragging fits the grid again; the glide below scrolls back into it.
            let content = grid.contentSize
            grid.frame = CGRect(origin: .zero, size: content)
            scroll.contentSize = content
            // Let go near an edge: glide so the handle and the cell past it are in view.
            let corner = grid.cornerCenter
            let reach = CGSize(
                width: TableSizeGridView.cell.width + TableSizeGridView.inset,
                height: TableSizeGridView.cell.height + TableSizeGridView.inset)
            let target = CGRect(
                x: corner.x - reach.width, y: corner.y - reach.height,
                width: reach.width * 2, height: reach.height * 2)
            UIView.animate(
                withDuration: 0.45, delay: 0, usingSpringWithDamping: 0.85, initialSpringVelocity: 0
            ) {
                self.clampOffset()
                self.scroll.scrollRectToVisible(target, animated: false)
            }
        }
    }

    private func update(fromGridPoint point: CGPoint) {
        let wanted = CGPoint(x: point.x + handleOffset.x, y: point.y + handleOffset.y)
        let snapped = grid.snap(dot: wanted, current: size)
        grid.drag(to: snapped.dot)
        size = snapped.size
    }

    private func record(_ gesture: UIGestureRecognizer) {
        let now = CACurrentMediaTime()
        samples.append((gesture.location(in: nil), now))
        samples.removeAll { now - $0.time > 0.1 }
    }

    /// The finger's speed over its last ~100 ms: long enough that the wobble of a lifting
    /// fingertip does not read as a flick.
    private func releaseVelocity() -> CGPoint {
        guard let first = samples.first, let last = samples.last,
            last.time - first.time > 0.008,
            CACurrentMediaTime() - last.time < 0.05
        else { return .zero }
        let dt = CGFloat(last.time - first.time)
        return CGPoint(
            x: (last.point.x - first.point.x) / dt, y: (last.point.y - first.point.y) / dt)
    }

    private func startLink() {
        stopLink()
        let link = CADisplayLink(target: self, selector: #selector(tick(_:)))
        link.add(to: .main, forMode: .common)
        self.link = link
        lastTick = CACurrentMediaTime()
    }

    private func stopLink() {
        link?.invalidate()
        link = nil
    }

    /// Scroll while the finger is near an edge, so dragging toward it keeps adding rows or columns.
    @objc private func tick(_ link: CADisplayLink) {
        let now = CACurrentMediaTime()
        let dt = min(0.05, now - lastTick)
        lastTick = now
        guard let finger = fingerInScroll else { return }
        let visible = CGRect(origin: .zero, size: scroll.bounds.size)
        let local = CGPoint(
            x: finger.x - scroll.contentOffset.x, y: finger.y - scroll.contentOffset.y)
        let edge: CGFloat = 50
        func speed(_ depth: CGFloat) -> CGFloat {
            Self.edgeSpeed * min(1, max(0, depth / edge))
        }
        var dx: CGFloat = 0
        var dy: CGFloat = 0
        if local.x > visible.maxX - edge { dx = speed(local.x - (visible.maxX - edge)) }
        if local.x < edge { dx = -speed(edge - local.x) }
        if local.y > visible.maxY - edge { dy = speed(local.y - (visible.maxY - edge)) }
        if local.y < edge { dy = -speed(edge - local.y) }
        guard dx != 0 || dy != 0 else { return }
        let before = scroll.contentOffset
        scroll.contentOffset = CGPoint(x: before.x + dx * dt, y: before.y + dy * dt)
        clampOffset()
        let moved = CGPoint(
            x: scroll.contentOffset.x - before.x, y: scroll.contentOffset.y - before.y)
        guard moved != .zero else { return }
        // The finger stays put on screen while the content slides under it.
        let newFinger = CGPoint(x: finger.x + moved.x, y: finger.y + moved.y)
        fingerInScroll = newFinger
        update(fromGridPoint: scroll.convert(newFinger, to: grid))
    }
}

// MARK: - Accessibility and Puppet

extension TableSizePickerView {
    /// The grid is one drag surface: to VoiceOver it is a single "Table size" element whose
    /// value is the size, with actions to add or remove a row or a column.
    fileprivate func setUpAccessibility() {
        scroll.isAccessibilityElement = true
        scroll.accessibilityLabel = localization.localizedText("editor.tablePicker.size")
        scroll.accessibilityValue = spokenSize
        func action(_ key: String, rows: Int, columns: Int) -> UIAccessibilityCustomAction {
            UIAccessibilityCustomAction(name: localization.localizedText(key)) { [weak self] _ in
                guard let self else { return false }
                self.setSize(
                    rows: self.currentSize.rows + rows, columns: self.currentSize.columns + columns)
                return true
            }
        }
        scroll.accessibilityCustomActions = [
            action("editor.tablePicker.addRow", rows: 1, columns: 0),
            action("editor.tablePicker.removeRow", rows: -1, columns: 0),
            action("editor.tablePicker.addColumn", rows: 0, columns: 1),
            action("editor.tablePicker.removeColumn", rows: 0, columns: -1),
        ]
    }

    var spokenSize: String {
        let rows = currentSize.rows
        let columns = currentSize.columns
        let rowWord = localization.localizedText(
            "editor.tablePicker.rows", arguments: ["count": rows])
        let columnWord = localization.localizedText(
            "editor.tablePicker.columns", arguments: ["count": columns])
        return "\(rows) \(rowWord), \(columns) \(columnWord)"
    }

    /// The picker's controls as Puppet verbs, through the same handlers: the grid has no
    /// control per cell, so SetTableSize sets what a drag would.
    fileprivate func puppetVerbs() -> [PuppetVerbs.Verb] {
        guard isAccepting else { return [] }
        return [
            .init("SetTableSize", required: ["rows", "columns"], integers: ["rows", "columns"]) {
                [weak self] arguments in
                guard let self else { return [:] }
                self.setSize(
                    rows: (arguments["rows"] as? Int) ?? self.currentSize.rows,
                    columns: (arguments["columns"] as? Int) ?? self.currentSize.columns)
                return ["rows": self.currentSize.rows, "columns": self.currentSize.columns]
            },
            .init("AddTable", controls: ["editor.tablePicker.add"]) { [weak self] _ in
                self?.commitFromVerb()
                return [:]
            },
            .init("CancelTablePicker", controls: ["common.actions.cancel"]) { [weak self] _ in
                self?.cancelFromVerb()
                return [:]
            },
        ]
    }
}
