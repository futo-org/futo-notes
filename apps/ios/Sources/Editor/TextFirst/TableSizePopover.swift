import UIKit

/// The table size picker on iPad: a popover from the Table button with the keyboard left as it
/// is, or against a floating keyboard that would cover that (the keyboard draws above the app):
/// see `TablePopoverPlacement`.
/// Swapping the keyboard for the picker (the text view's `inputView`, as on iPhone) crashed
/// an iPad inside UIKit's keyboard swap (crash #1884, `_UIRemoteKeyboardPlaceholderView`
/// "no common ancestor"), a UIKit fault no app code can catch; a popover never swaps it.
final class TableSizePopoverController: UIViewController, UIPopoverPresentationControllerDelegate {
    static let width: CGFloat = 380

    let picker: TableSizePickerView
    /// The editor whose Table button opened it.
    private(set) weak var owner: AnyObject?
    /// The view its placements are in.
    private weak var anchor: UIView?
    /// Where it points in its anchor for a picker of a size: asked again when the picker's
    /// height or the window changes.
    private let place: (CGSize) -> TablePopoverPlacement?

    init(
        picker: TableSizePickerView, owner: AnyObject, from anchor: UIView,
        place: @escaping (CGSize) -> TablePopoverPlacement?
    ) {
        self.picker = picker
        self.owner = owner
        self.place = place
        self.anchor = anchor
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .popover
        popoverPresentationController?.sourceView = anchor
        popoverPresentationController?.delegate = self
        picker.onHeightChange = { [weak self] in self?.fitContent() }
        // Its footer measures its height in layout (a larger text size or a longer translation
        // wraps it): lay it out at its width first, so the placement uses the real height.
        picker.frame = CGRect(
            x: 0, y: 0, width: Self.width, height: picker.intrinsicContentSize.height)
        picker.layoutIfNeeded()
        fitContent()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func loadView() { view = picker }

    private func fitContent() {
        let size = CGSize(width: Self.width, height: picker.intrinsicContentSize.height)
        if let placement = place(size), let popover = popoverPresentationController {
            popover.sourceRect = placement.rect
            popover.permittedArrowDirections = placement.arrows
        }
        preferredContentSize = size
    }

    /// The window turned or resized: placed again for it.
    func popoverPresentationController(
        _ controller: UIPopoverPresentationController,
        willRepositionPopoverTo rect: UnsafeMutablePointer<CGRect>,
        in view: AutoreleasingUnsafeMutablePointer<UIView>
    ) {
        guard let anchor, let placement = place(preferredContentSize) else { return }
        view.pointee = anchor
        rect.pointee = placement.rect
        controller.permittedArrowDirections = placement.arrows
    }

    /// A tap outside: cancelled at once, so an Add still animating cannot insert as it goes.
    func presentationControllerWillDismiss(_ controller: UIPresentationController) {
        picker.leave()
    }

    /// A popover in every size class: a narrow iPad window would otherwise turn it into a sheet.
    func adaptivePresentationStyle(
        for controller: UIPresentationController, traitCollection: UITraitCollection
    ) -> UIModalPresentationStyle { .none }
}

/// Where the iPad picker's popover points, in one view's coordinates.
struct TablePopoverPlacement: Equatable {
    var rect: CGRect
    var arrows: UIPopoverArrowDirection

    /// UIKit's popover margin from the window's edges and its arrow's height (iPadOS 27.2).
    static let margin: CGFloat = 10
    static let arrow: CGFloat = 26

    /// `content`: the picker's size; `button`: the Table button; `keyboard`: a floating
    /// keyboard; `area`: the room a popover may use (the safe area above the toolbar).
    /// Without a floating keyboard, or with one clear of the button's popover, the popover
    /// points at the button. Otherwise it sits against the keyboard on the first side with
    /// room: above, left, right (never below: a keyboard over the button's popover leaves less
    /// room than that popover above the toolbar); with room on none, above or below, where
    /// there is more, and UIKit shortens it. The arrow adds to the popover's height above or
    /// below its anchor and to its width beside it; the margins keep it off the area's edges.
    static func place(content: CGSize, button: CGRect, keyboard: CGRect?, area: CGRect) -> Self {
        let onButton = Self(rect: button, arrows: [.down, .up])
        guard let keyboard else { return onButton }
        let tall = content.height + arrow
        let left = max(
            min(button.midX - content.width / 2, area.maxX - margin - content.width),
            area.minX + margin)
        let fromButton = CGRect(
            x: left, y: button.minY - tall, width: content.width, height: tall)
        guard fromButton.intersects(keyboard) else { return onButton }
        func at(_ x: CGFloat, _ y: CGFloat, _ arrows: UIPopoverArrowDirection) -> Self {
            Self(rect: CGRect(x: x, y: y, width: 0, height: 0), arrows: arrows)
        }
        let above = keyboard.minY - area.minY
        let beside = content.width + arrow + 2 * margin
        let tallEnough = area.height >= content.height + 2 * margin
        if above >= tall + 2 * margin { return at(keyboard.midX, keyboard.minY, .down) }
        if tallEnough, keyboard.minX - area.minX >= beside {
            return at(keyboard.minX, keyboard.midY, .right)
        }
        if tallEnough, area.maxX - keyboard.maxX >= beside {
            return at(keyboard.maxX, keyboard.midY, .left)
        }
        return above >= area.maxY - keyboard.maxY
            ? at(keyboard.midX, keyboard.minY, .down) : at(keyboard.midX, keyboard.maxY, .up)
    }
}
