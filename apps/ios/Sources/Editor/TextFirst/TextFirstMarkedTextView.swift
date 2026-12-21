import UIKit

class TextFirstMarkedTextView: UITextView {
    // Selection callbacks inside setMarkedText precede the composition's text report.
    private(set) var updatingMarkedText = false

    override func setMarkedText(_ markedText: String?, selectedRange: NSRange) {
        updatingMarkedText = true
        super.setMarkedText(markedText, selectedRange: selectedRange)
        updatingMarkedText = false
        reportMarkedTextSelection()
    }

    func reportMarkedTextSelection() {
        guard !updatingMarkedText, let markedTextRange else { return }
        let end = offset(from: beginningOfDocument, to: markedTextRange.end)
        guard selectedRange != NSRange(location: end, length: 0) else { return }
        delegate?.textViewDidChangeSelection?(self)
    }
}
