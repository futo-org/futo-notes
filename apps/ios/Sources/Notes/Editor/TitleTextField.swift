import SwiftUI
import UIKit

/// A note title that is still the auto-assigned placeholder: exactly "Untitled",
/// or a dedup variant "Untitled-N" (see the Rust store's `unique_note_id`, which
/// appends `-2`, `-3`, …). Tapping such a title selects it whole so a keystroke
/// replaces it; any other title takes the caret at the tapped character.
func isPlaceholderTitle(_ t: String) -> Bool {
    if t == "Untitled" { return true }
    guard t.hasPrefix("Untitled-") else { return false }
    let suffix = t.dropFirst("Untitled-".count)
    return !suffix.isEmpty && suffix.allSatisfy(\.isNumber)
}

/// The title's view: a text view that sizes itself to its text (no scrolling), so a long title
/// wraps onto more lines instead of being clipped, with the placeholder drawn while it is empty.
final class TitleTextView: UITextView {
    let placeholderLabel = UILabel()

    init() {
        super.init(frame: .zero, textContainer: nil)
        isScrollEnabled = false
        backgroundColor = .clear
        textContainerInset = .zero
        textContainer.lineFragmentPadding = 0
        placeholderLabel.textColor = .placeholderText
        placeholderLabel.numberOfLines = 0
        placeholderLabel.isAccessibilityElement = false
        addSubview(placeholderLabel)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var font: UIFont? {
        didSet {
            placeholderLabel.font = font
            applyVerticalRoom()
        }
    }

    /// The title once was a single-line field, which centres its text in a line a little
    /// taller than the glyphs; the same room above and below keeps the note's text where it
    /// has always started.
    private func applyVerticalRoom() {
        guard let font else { return }
        let reference = UITextField()
        reference.font = font
        reference.text = "Ag"
        let fieldHeight = reference.systemLayoutSizeFitting(
            CGSize(width: 1000, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        ).height
        let total = max(0, fieldHeight - font.lineHeight)
        // The field puts its text on the next whole pixel down.
        let scale = traitCollection.displayScale > 0 ? traitCollection.displayScale : 2
        let top = (total / 2 * scale).rounded(.up) / scale
        textContainerInset = UIEdgeInsets(top: top, left: 0, bottom: total - top, right: 0)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        applyVerticalRoom()
    }

    override var text: String! {
        didSet { updatePlaceholder() }
    }

    /// One line of the title with its room.
    var minimumHeight: CGFloat {
        (font?.lineHeight ?? 0) + textContainerInset.top + textContainerInset.bottom
    }

    func updatePlaceholder() {
        placeholderLabel.isHidden = !(text ?? "").isEmpty
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        placeholderLabel.frame = CGRect(
            x: textContainerInset.left + textContainer.lineFragmentPadding,
            y: textContainerInset.top,
            width: bounds.width - textContainerInset.left - textContainerInset.right
                - 2 * textContainer.lineFragmentPadding,
            height: placeholderLabel.sizeThatFits(
                CGSize(width: max(1, bounds.width), height: .greatestFiniteMagnitude)
            ).height)
    }
}

/// Inline, tappable note title — the iOS counterpart of Android's title
/// `BasicTextField`. Backed by a self-sizing `UITextView` so a long title wraps (it must never
/// be cut off at the accessibility text sizes) and so the tap behavior is exact:
/// beginning to edit a placeholder title selects the whole text (a keystroke
/// replaces it), while a real title keeps UIKit's tap-positioned caret. Return leaves the
/// title for the note; a title never holds a newline. Text edits are reported via `onChange`
/// (the editor debounces the rename).
// Not `private`: TitleTextFieldLayoutTests hosts it to measure its width, and
// `@testable import` cannot reach a private type.
struct TitleTextField: UIViewRepresentable {
    @Binding var text: String
    let placeholder: String
    var onChange: (String) -> Void
    /// A forbidden character was typed and stripped (drives the transient warning).
    var onForbidden: () -> Void = {}
    /// Return transfers focus to the editor that owns this title field.
    var onSubmit: () -> Void = {}
    /// The height of the screen the title sits in; the title takes at most 40% of it and scrolls
    /// inside itself past that, so a very long title at the accessibility sizes cannot push the
    /// note out of reach. Zero (not measured yet) means no cap.
    var containerHeight: CGFloat = 0
    /// Read so a change of text size or Bold Text runs `updateUIView`, which re-reads the font.
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.legibilityWeight) private var legibilityWeight

    func makeUIView(context: Context) -> TitleTextView {
        let tv = TitleTextView()
        tv.delegate = context.coordinator
        tv.font = Typography.noteTitle
        tv.text = text
        tv.placeholderLabel.text = placeholder
        tv.textColor = .label
        tv.returnKeyType = .done
        // Titles are proper nouns as often as sentences; don't fight the user.
        tv.autocapitalizationType = .sentences
        tv.accessibilityIdentifier = "note-title-field"
        tv.setContentHuggingPriority(.required, for: .vertical)
        tv.setContentCompressionResistancePriority(.required, for: .vertical)
        return tv
    }

    func updateUIView(_ uiView: TitleTextView, context: Context) {
        context.coordinator.parent = self
        uiView.placeholderLabel.text = placeholder
        uiView.font = Typography.noteTitle
        // Adopt external title changes (a debounced/remote rename rewrote it)
        // WITHOUT stomping what the user is actively typing.
        if !uiView.isFirstResponder, uiView.text != text {
            uiView.text = text
        }
    }

    /// Take the offered width verbatim instead of the width the text wants
    /// (list.md), and the height the text needs at that width. A definite proposal is a real
    /// layout slot, so the field fills it and no more. A nil/infinite proposal is SwiftUI
    /// asking for an ideal size, where the natural text width is the honest answer —
    /// returning nil defers to it.
    func sizeThatFits(
        _ proposal: ProposedViewSize, uiView: TitleTextView, context: Context
    ) -> CGSize? {
        guard let width = proposal.width, width.isFinite else { return nil }
        let natural = uiView.sizeThatFits(
            CGSize(width: width, height: .greatestFiniteMagnitude)
        ).height
        // Never less than one line, however small the screen.
        let cap = containerHeight > 0 ? max(containerHeight * 0.4, uiView.minimumHeight) : natural
        let scrolls = natural > cap + 0.5
        if uiView.isScrollEnabled != scrolls { uiView.isScrollEnabled = scrolls }
        return CGSize(width: width, height: min(natural, cap))
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    final class Coordinator: NSObject, UITextViewDelegate {
        var parent: TitleTextField
        init(_ parent: TitleTextField) { self.parent = parent }

        /// Newlines removed silently; forbidden filesystem chars removed and
        /// reported (desktop parity — the illegal char never persists). `SetTitle` too.
        static func stripped(_ text: String) -> (text: String, hadForbidden: Bool) {
            let withoutNewlines = text.replacingOccurrences(of: "\n", with: "")
            let cleaned = String(
                String.UnicodeScalarView(
                    withoutNewlines.unicodeScalars.filter {
                        !TitleSpec.forbiddenScalars.contains($0)
                    }))
            return (cleaned, cleaned != withoutNewlines)
        }

        /// Filter every edit BEFORE UIKit applies it, so UIKit's undo stack only
        /// records edits that really happened. Rewriting `tf.text` after the fact
        /// left undo replaying a range past the new end — crash 1747
        /// (NSRangeException in NSMutableRLEArray).
        func textView(
            _ tf: UITextView, shouldChangeTextIn range: NSRange, replacementText string: String
        ) -> Bool {
            // Return (software or hardware) hands the focus to the note and adds no newline.
            if string == "\n", tf.markedTextRange == nil {
                tf.resignFirstResponder()
                parent.onSubmit()
                return false
            }
            // IME composition edits marked text; textViewDidChange filters it on commit.
            guard tf.markedTextRange == nil else { return true }
            let current = (tf.text ?? "") as NSString
            // Refuse rather than throw on a range past the end.
            guard NSMaxRange(range) <= current.length else { return false }
            let (cleaned, hadForbidden) = Self.stripped(string)
            let allowed = current.longestPrefix(
                of: cleaned, replacing: range, within: TitleSpec.maxLength)
            guard allowed != string else { return true }
            if allowed.isEmpty && range.length == 0 {
                if hadForbidden { parent.onForbidden() }
            } else {
                // Warn after the replace: its editingChanged → onChange clears the warning.
                tf.replaceAfterCurrentEdit(range, with: allowed) {
                    if hadForbidden { self.parent.onForbidden() }
                }
            }
            return false
        }

        func textViewDidChange(_ tf: UITextView) {
            (tf as? TitleTextView)?.updatePlaceholder()
            // Past the height cap the title scrolls inside itself: the caret stays in view.
            if tf.isScrollEnabled { tf.scrollRangeToVisible(tf.selectedRange) }
            let text = tf.text ?? ""
            var strippedForbidden = false
            // Backstop for input that skipped the delegate, such as an IME
            // composition. A programmatic `text` write invalidates UIKit's undo
            // stack, so clear it rather than let undo crash.
            if tf.markedTextRange == nil {
                let (cleaned, hadForbidden) = Self.stripped(text)
                let capped = String(cleaned.prefix(TitleSpec.maxLength))
                if capped != text {
                    tf.text = capped
                    tf.undoManager?.removeAllActions()
                    strippedForbidden = hadForbidden
                }
            }
            parent.text = tf.text ?? ""
            parent.onChange(tf.text ?? "")
            // After onChange, which clears the warning.
            if strippedForbidden { parent.onForbidden() }
        }

        func textViewDidBeginEditing(_ tf: UITextView) {
            // Placeholder title → select all so a keystroke replaces it. Real
            // title → leave UIKit's tap-positioned caret alone. Async so it runs
            // AFTER UIKit places the caret from the tap (otherwise the tap wins).
            guard isPlaceholderTitle(tf.text ?? "") else { return }
            DispatchQueue.main.async { tf.selectAll(nil) }
        }
    }
}
