import SwiftUI
import UIKit

/// The table size picker's Cancel, size label and Add. One row while the widest label (40 × 20,
/// at this text size and language) fits between the buttons; else the label goes above them, on
/// two lines when one is too wide, and the buttons stack once they do not fit side by side. The
/// label and the buttons get explicit sizes, so nothing wraps mid-word, nothing runs under
/// another control, and a drag never reflows the footer.
final class TableSizePickerFooter: UIStackView {
    static let rowHeight: CGFloat = 44
    private static let unbounded = CGSize(
        width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)

    /// The footer's height at its width; `onHeightChange` hears when it changes.
    private(set) var height = rowHeight
    var onHeightChange: (() -> Void)?

    private let bar = UIStackView()
    private let cancel: UIButton
    private let add: UIButton
    private let label: UIView
    private let labelModel: TableSizeLabelModel
    /// The label at 40 × 20 on one line and on two, never shown: the label is given the size
    /// of the one in use.
    private let widestHosts: [UIHostingController<TableSizeLabel>]
    private let labelSize: [NSLayoutConstraint]
    /// Each button at least as wide as its title on one line: a button squeezed once reports
    /// its wrapped title as its size and would stay squeezed.
    private let buttonWidths: [NSLayoutConstraint]
    private var fit: [CGFloat] = []

    init(
        cancel: UIButton, label: UIView, add: UIButton, labelModel: TableSizeLabelModel,
        localization: Localization
    ) {
        self.cancel = cancel
        self.add = add
        self.label = label
        self.labelModel = labelModel
        widestHosts = [false, true].map { twoLines in
            let model = TableSizeLabelModel()
            model.size = TableSizePickerView.Size(
                rows: TableSizePickerView.maxRows, columns: TableSizePickerView.maxColumns)
            model.twoLines = twoLines
            return UIHostingController(
                rootView: TableSizeLabel(model: model, localization: localization))
        }
        labelSize = [
            label.widthAnchor.constraint(equalToConstant: 0),
            label.heightAnchor.constraint(equalToConstant: 0),
        ]
        buttonWidths = [cancel, add].map {
            $0.widthAnchor.constraint(greaterThanOrEqualToConstant: 0)
        }
        super.init(frame: .zero)
        for view in [cancel, label, add] { bar.addArrangedSubview(view) }
        bar.axis = .horizontal
        bar.alignment = .center
        bar.distribution = .equalCentering
        bar.spacing = 8
        addArrangedSubview(bar)
        axis = .vertical
        alignment = .fill
        spacing = 4
        for host in widestHosts {
            host.view.isHidden = true
            addSubview(host.view)
        }
        NSLayoutConstraint.activate(
            labelSize + buttonWidths + [
                heightAnchor.constraint(greaterThanOrEqualToConstant: Self.rowHeight)
            ])
        registerForTraitChanges([
            UITraitPreferredContentSizeCategory.self, UITraitLegibilityWeight.self,
        ]) { (footer: TableSizePickerFooter, _) in
            footer.setNeedsLayout()
        }
    }

    required init(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let width = bounds.width
        guard width > 0 else { return }
        // Measured on every pass: after a text size change the buttons report their new size
        // only once they have laid out, which asks for another pass. A button's own size is
        // its title on one line (its intrinsic size is the wrapped title once squeezed).
        let oneLine = widestHosts[0].sizeThatFits(in: Self.unbounded)
        let measured = [
            width, cancel.sizeThatFits(Self.unbounded).width,
            add.sizeThatFits(Self.unbounded).width, oneLine.width, oneLine.height,
        ]
        if measured != fit {
            fit = measured
            arrange(width: width, cancel: measured[1], add: measured[2], oneLine: oneLine)
        }
        let fitting = max(
            Self.rowHeight,
            systemLayoutSizeFitting(
                CGSize(width: width, height: 0), withHorizontalFittingPriority: .required,
                verticalFittingPriority: .fittingSizeLevel
            ).height)
        if abs(fitting - height) > 0.5 {
            height = fitting
            onHeightChange?()
        }
    }

    private func arrange(width: CGFloat, cancel: CGFloat, add: CGFloat, oneLine: CGSize) {
        let buttons = cancel + add + bar.spacing
        let row = buttons + oneLine.width + bar.spacing <= width
        let twoLines = !row && oneLine.width > width
        let size = twoLines ? widestHosts[1].sizeThatFits(in: Self.unbounded) : oneLine
        buttonWidths[0].constant = min(cancel, width)
        buttonWidths[1].constant = min(add, width)
        labelSize[0].constant = min(size.width, width)
        labelSize[1].constant = size.height
        labelModel.twoLines = twoLines
        label.removeFromSuperview()
        if row {
            bar.insertArrangedSubview(label, at: 1)
        } else {
            insertArrangedSubview(label, at: 0)
        }
        bar.axis = row || buttons <= width ? .horizontal : .vertical
    }
}
