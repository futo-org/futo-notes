import UIKit

/// The table size picker on iPad: a popover from the Table button with the keyboard left as it
/// is, or, while the keyboard floats (it draws above the app and would cover the popover), a
/// panel in the middle of the window with the keyboard put away until the picker closes.
/// Swapping the keyboard for the picker (the text view's `inputView`, as on iPhone) crashed
/// an iPad inside UIKit's keyboard swap (crash #1884, `_UIRemoteKeyboardPlaceholderView`
/// "no common ancestor"), a UIKit fault no app code can catch; a popover never swaps it.
final class TableSizePopoverController: UIViewController, UIPopoverPresentationControllerDelegate {
    static let width: CGFloat = 380

    let picker: TableSizePickerView
    /// The editor whose Table button opened it.
    private(set) weak var owner: AnyObject?
    /// The keyboard was put away for it (it floated): a cancel brings it back.
    let keyboardPutAway: Bool
    /// The editor closed it (Table again, the keyboard going away, the note deleted
    /// elsewhere), not the person: nothing to give the keyboard back to.
    var closedByEditor = false

    /// `rect` in `anchor`: the Table button, or with `keyboardPutAway` the middle of the
    /// window, where it shows without an arrow.
    init(
        picker: TableSizePickerView, owner: AnyObject, from anchor: UIView, rect: CGRect,
        keyboardPutAway: Bool
    ) {
        self.picker = picker
        self.owner = owner
        self.keyboardPutAway = keyboardPutAway
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .popover
        guard let popover = popoverPresentationController else { return }
        popover.sourceView = anchor
        popover.sourceRect = rect
        popover.permittedArrowDirections = keyboardPutAway ? [] : [.down, .up]
        popover.delegate = self
        picker.onHeightChange = { [weak self] in self?.fitContent() }
        fitContent()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func loadView() { view = picker }

    private func fitContent() {
        preferredContentSize = CGSize(
            width: Self.width, height: picker.intrinsicContentSize.height)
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
