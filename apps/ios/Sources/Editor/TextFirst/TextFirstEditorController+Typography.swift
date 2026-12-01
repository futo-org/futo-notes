import UIKit

// The note follows the system text size and Bold Text while it is open. Every font and size-
// linked metric is read from `Typography` when the note is styled, so a change is a restyle of
// the whole note, with the selection, the caret and the first visible line kept where they were.

extension TextFirstEditorController {
    /// Hear of a change to the text size or Bold Text. Called once, as the view is set up.
    func observeTextAppearance() {
        for name in Typography.changes {
            NotificationCenter.default.addObserver(
                self, selector: #selector(textAppearanceChanged), name: name, object: nil)
        }
        // Bold Text also arrives as a trait of the view, which does not wait for the
        // accessibility notification.
        textView.registerForTraitChanges([UITraitLegibilityWeight.self]) {
            (view: TextFirstTextView, _) in view.controller?.textAppearanceChanged()
        }
    }

    @objc func textAppearanceChanged() {
        applyTextAppearance(attempt: 0)
    }

    /// Restyle the whole note in the new size and weight. A composition in progress or an
    /// engine job in flight is not interrupted: the change waits for it (a note still opening
    /// styles itself with the new size when it lands).
    private func applyTextAppearance(attempt: Int) {
        guard !closed, !opening else { return }
        if textView.markedTextRange != nil || engineComposing || engineBusy {
            guard attempt < 20 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
                MainActor.assumeIsolated { self?.applyTextAppearance(attempt: attempt + 1) }
            }
            return
        }
        let anchor = captureScrollAnchor()
        let selection = textView.selectedRange
        tablesWidth = 0
        restyleWholeNote()
        // What the next character typed looks like: the font of the character before the caret
        // (so a bold or heading run goes on), in the new size.
        var typing = Self.baseAttributes
        if selection.length == 0, selection.location > 0, selection.location <= storage.length,
            let font = storage.attribute(
                .font, at: selection.location - 1, effectiveRange: nil) as? UIFont
        {
            typing[.font] = font
        }
        textView.typingAttributes = Self.withoutAtomLook(typing)
        syncEmptyLineTypingAttributes()
        _ = assertTrailingTypingAttributes()
        cellEditor?.typographyChanged()
        if let manager = textView.textLayoutManager {
            manager.invalidateLayout(for: manager.documentRange)
        }
        textView.setNeedsLayout()
        textView.layoutIfNeeded()
        restoreScrollAnchor(anchor, widthChange: true)
        textView.setNeedsDisplay()
    }
}
