import UIKit

// The note follows the system text size and Bold Text while it is open. Every font and size-
// linked metric is read from `Typography` when the note is styled, so a change is a restyle of
// the whole note, with the selection, the caret and the first visible line kept where they were.

/// Where a text size or Bold Text change stands.
struct TextAppearanceState {
    /// Changed and not restyled yet: waits through quick open, a composition or an engine job.
    var pending = false
    var scheduled = false
    /// The size and weight the note was last styled for.
    var styled: Typography.Appearance?
    /// Slices are repainting a long note in a new size: each keeps the first visible line put.
    var restyling = false
}

extension TextFirstEditorController {
    /// The note's body font and the attributes a plain character starts with.
    static var bodyFont: UIFont { Typography.body }
    static var baseAttributes: [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineSpacing = Typography.lineSpacing
        return [.font: bodyFont, .foregroundColor: UIColor.label, .paragraphStyle: paragraph]
    }

    /// Hear of a change to the text size or Bold Text. Called once, as the view is set up.
    func observeTextAppearance() {
        appearance.styled = Typography.Appearance.current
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

    /// A size and a Bold Text change often arrive together (a notification and a trait
    /// callback each): they are one restyle, taken on the next turn of the main queue.
    @objc func textAppearanceChanged() {
        appearance.pending = true
        scheduleTextAppearance()
    }

    /// Restyle for a change that is waiting, on the next turn of the main queue; while the note
    /// cannot take it (still opening, composing, an engine job running) it looks again every
    /// quarter second, for as long as the change is pending.
    func scheduleTextAppearance(after delay: Double = 0) {
        guard appearance.pending, !appearance.scheduled else { return }
        appearance.scheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.appearance.scheduled = false
                self.applyTextAppearance()
            }
        }
    }

    /// Restyle the note in the new size and weight. A composition in progress, an engine job
    /// in flight or a note still opening is not interrupted: the change stays pending.
    private func applyTextAppearance() {
        guard appearance.pending, !closed else { return }
        guard !engineBusy, !engineComposing, textView.markedTextRange == nil else {
            scheduleTextAppearance(after: 0.25)
            return
        }
        appearance.pending = false
        // Bold Text arrives as a notification and as a trait callback: the second finds the
        // note already styled for what the first brought.
        let now = Typography.Appearance.current
        guard now != appearance.styled else { return }
        appearance.styled = now
        let anchor = captureScrollAnchor()
        tablesWidth = 0
        restyleWholeNote()
        refreshTypingAttributes()
        cellEditor?.typographyChanged()
        if let manager = textView.textLayoutManager {
            manager.invalidateLayout(for: manager.documentRange)
        }
        textView.setNeedsLayout()
        textView.layoutIfNeeded()
        restoreScrollAnchor(anchor, widthChange: true)
        textView.setNeedsDisplay()
    }

    /// What the next character typed looks like: the font of the character before the caret
    /// (so a bold or heading run goes on), in the current size. Run again when a long note's
    /// slices finish, for a caret that was outside the first window restyled.
    func refreshTypingAttributes() {
        let selection = textView.selectedRange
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
    }
}
