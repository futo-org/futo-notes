import Combine
import SwiftUI
import UIKit

/// PROTOTYPE: the Table button's size picker. It stands in for the keyboard (the text view's
/// `inputView`): a grid of cells with the chosen size lit and a handle on its bottom-right
/// corner. Drag the handle (or anywhere on the grid) to resize; the grid grows one row and
/// column past the selection and scrolls when the finger nears its edge.
final class TableSizePickerView: UIInputView {
    struct Size: Equatable {
        var rows: Int
        var columns: Int
    }

    static let maxRows = 40
    static let maxColumns = 20

    /// nil = cancelled. `fromWindow` is true when the keyboard went away under the picker.
    var onFinish: ((Size?, _ fromWindow: Bool) -> Void)?

    private let scroll = UIScrollView()
    private let grid = TableSizeGridView()
    private let labelModel = TableSizeLabelModel()
    private lazy var labelHost = UIHostingController(rootView: TableSizeLabel(model: labelModel))
    private let addButton = UIButton(configuration: .filled())
    private let cancelButton = UIButton(configuration: .plain())
    private let haptics = UISelectionFeedbackGenerator()
    private let thud = UIImpactFeedbackGenerator(style: .rigid)
    private var finished = false
    private var tunerHost: UIHostingController<TableSizeTunerPanel>?
    private var tuningWatch: AnyCancellable?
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
        }
    }

    // Drag state
    private var handleOffset = CGPoint.zero
    private var fingerInScroll: CGPoint?
    private var link: CADisplayLink?
    private var lastTick: CFTimeInterval = 0

    init() {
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
        add.title = "Add"
        add.baseBackgroundColor = UIColor(Theme.primary)
        add.cornerStyle = .capsule
        addButton.configuration = add
        addButton.addAction(UIAction { [weak self] _ in self?.commit() }, for: .touchUpInside)
        addButton.accessibilityIdentifier = "table-picker-add"
        Self.addPressBounce(to: addButton)

        var cancel = cancelButton.configuration!
        cancel.title = "Cancel"
        cancel.baseForegroundColor = .secondaryLabel
        cancelButton.configuration = cancel
        cancelButton.addAction(UIAction { [weak self] _ in self?.finish(nil) }, for: .touchUpInside)

        let bar = UIStackView(arrangedSubviews: [cancelButton, labelHost.view, addButton])
        bar.axis = .horizontal
        bar.alignment = .center
        bar.distribution = .equalCentering

        let separator = UIView()
        separator.backgroundColor = .separator

        for view in [scroll, separator, bar] {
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
            bar.topAnchor.constraint(equalTo: separator.bottomAnchor, constant: 8),
            bar.leadingAnchor.constraint(equalTo: guide.leadingAnchor, constant: 12),
            bar.trailingAnchor.constraint(equalTo: guide.trailingAnchor, constant: -12),
            bar.bottomAnchor.constraint(equalTo: guide.bottomAnchor, constant: -6),
            bar.heightAnchor.constraint(equalToConstant: 44),
        ])
        haptics.prepare()
        refresh(animated: false)
        tuningWatch = TableSizeTuning.shared.layoutChanged
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.replayEntrance() }
    }

    /// Debug: float the tuner's sliders over the note, in the app's own window.
    func showTuner(in window: UIWindow?) {
        // `defaults write com.futo.notes.dev tableTunerHidden -bool YES` hides it (recordings).
        guard let window, tunerHost == nil,
            !UserDefaults.standard.bool(forKey: "tableTunerHidden")
        else { return }
        let host = UIHostingController(
            rootView: TableSizeTunerPanel(
                replayEntrance: { [weak self] in self?.replayEntrance() },
                replayCommit: { [weak self] in _ = self?.grid.playCommit() }))
        host.view.backgroundColor = .clear
        host.sizingOptions = .intrinsicContentSize
        host.view.translatesAutoresizingMaskIntoConstraints = false
        window.addSubview(host.view)
        NSLayoutConstraint.activate([
            host.view.topAnchor.constraint(
                equalTo: window.safeAreaLayoutGuide.topAnchor, constant: 52),
            host.view.leadingAnchor.constraint(equalTo: window.leadingAnchor),
            host.view.trailingAnchor.constraint(equalTo: window.trailingAnchor),
        ])
        tunerHost = host
    }

    private func hideTuner() {
        tunerHost?.view.removeFromSuperview()
        tunerHost = nil
    }

    private func replayEntrance() {
        grid.rebuild()
        refresh(animated: false)
        grid.playEntrance()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override var intrinsicContentSize: CGSize {
        CGSize(width: UIView.noIntrinsicMetric, height: 300)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil, !entered else { return }
        entered = true
        grid.playEntrance()
    }

    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if newWindow == nil, !finished {
            finished = true
            hideTuner()
            stopLink()
            onFinish?(nil, true)
        }
    }

    private func finish(_ size: Size?) {
        guard !finished else { return }
        finished = true
        hideTuner()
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
        let content = grid.contentSize
        grid.frame = CGRect(origin: .zero, size: content)
        scroll.contentSize = content
        clampOffset()
        if animated {
            withAnimation(.snappy(duration: TableSizeTuning.shared("labelDuration"))) {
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
            let handle = grid.cornerCenter
            // Grab the handle where the finger lands on it; elsewhere, jump to the cell touched.
            if hypot(inGrid.x - handle.x, inGrid.y - handle.y) < 36 {
                handleOffset = CGPoint(x: handle.x - inGrid.x, y: handle.y - inGrid.y)
            } else {
                handleOffset = .zero
            }
            grid.beginDrag()
            fingerInScroll = inScroll
            update(fromGridPoint: inGrid)
            startLink()
        case .changed:
            fingerInScroll = inScroll
            update(fromGridPoint: inGrid)
        default:
            fingerInScroll = nil
            stopLink()
            grid.endDrag()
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
                self.scroll.scrollRectToVisible(target, animated: false)
            }
        }
    }

    private func update(fromGridPoint point: CGPoint) {
        let target = CGPoint(x: point.x + handleOffset.x, y: point.y + handleOffset.y)
        size = grid.size(at: target)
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
            TableSizeTuning.shared.cg("edgeSpeed") * min(1, max(0, depth / edge))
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

// MARK: - Label

final class TableSizeLabelModel: ObservableObject {
    @Published var size = TableSizePickerView.Size(rows: 2, columns: 2)
}

/// "3 rows × 4 columns", each number rolling to its new value.
struct TableSizeLabel: View {
    @ObservedObject var model: TableSizeLabelModel

    var body: some View {
        HStack(spacing: 4) {
            Text("\(model.size.rows)")
                .contentTransition(.numericText(value: Double(model.size.rows)))
                .foregroundStyle(Theme.primary)
            Text(model.size.rows == 1 ? "row" : "rows")
            Text("×").foregroundStyle(.secondary)
            Text("\(model.size.columns)")
                .contentTransition(.numericText(value: Double(model.size.columns)))
                .foregroundStyle(Theme.primary)
            Text(model.size.columns == 1 ? "column" : "columns")
        }
        .font(.headline.monospacedDigit())
        .lineLimit(1)
        .fixedSize()
    }
}
