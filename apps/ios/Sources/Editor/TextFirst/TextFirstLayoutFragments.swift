import UIKit

// Bullets, numbers, checkboxes, quote bars, code backgrounds and dividers, drawn by
// NSTextLayoutFragment subclasses from the block facts the engine sent. A list item's marker
// and a divider are each one hidden U+FFFC in the text; the art is drawn where it is laid out.

extension NSAttributedString.Key {
    /// `TextFirstBlockAttribute` on every character of a drawn line (including its newline).
    static let tfBlock = NSAttributedString.Key("futo.tf.block")
    /// A heading's level (Int) on its drawn characters, so whether the caret's line is a heading
    /// does not depend on which toolbar highlight is lit (the toolbar lights only H1 to H3).
    static let tfHeading = NSAttributedString.Key("futo.tf.heading")
    /// An external link's destination, on its glyphs.
    static let tfLinkURL = NSAttributedString.Key("futo.tf.linkURL")
    /// A resolved wikilink's note id, on its glyphs.
    static let tfWikilink = NSAttributedString.Key("futo.tf.wikilink")
    /// On a list item's marker unit: the U+FFFC the engine puts at the item's start, hidden and
    /// widened to the item's marker column, where its bullet, number or checkbox is drawn.
    static let tfListMarker = NSAttributedString.Key("futo.tf.listMarker")
}

/// What the engine said about one line that draws something besides text.
final class TextFirstBlockAttribute: NSObject {
    var quoteDepth = 0
    var code = false
    var codeLanguage: String?
    var divider = false
    /// The heading level of an empty last line (0 elsewhere: a heading's own characters carry
    /// its font), so the line starts as the heading it is.
    var heading = 0
    /// A list line, or an indented plain line (`.plain`): the line's own indent in columns
    /// and its marker as typed, as the engine reports them.
    var list: TextFirstListRow?
    /// The line starts with its item's marker unit, so its first row starts a marker column
    /// before the text (a loose list's blank line and an indented plain line have none).
    var holdsMarkerUnit = false

    /// Where the line's text starts after its indent and marker column; wrapped rows hang here.
    var listIndent: CGFloat { continuedTextStart ?? list.map(TextFirstMetrics.listIndent) ?? 0 }
    /// On an indented plain line: where the text of the item it continues starts (a wide
    /// number's text starts further in than the list column).
    var continuedTextStart: CGFloat?
    /// The marker column the line's first row gives its marker unit, 0 when it has none.
    var markerColumn: CGFloat {
        guard holdsMarkerUnit, let list else { return 0 }
        return TextFirstMetrics.markerColumn(list)
    }
    /// A list item, which draws a marker (an indented plain line draws only its indent).
    var isItem: Bool { list.map { $0.marker != .plain } ?? false }
}

typealias TextFirstListRow = (
    indent: Int, level: Int, marker: EditorListMarker, text: String, checked: Bool
)

enum TextFirstMetrics {
    /// The engine's nesting level determines layout, independent of source whitespace.
    /// Indents, marker columns and gaps scale with the text up to xxxL and stop there
    /// (`Typography.gutter`): beyond it they would take the text column. Quote bars scale fully.
    static var listLevel: CGFloat { Typography.gutter(24) }
    /// A bullet's or checkbox's column, and the narrowest a number's.
    static var markerStep: CGFloat { Typography.gutter(30) }
    /// The gap between a number and its item's text.
    static var numberGap: CGFloat { Typography.gutter(6) }
    static var numberFont: UIFont { Typography.listNumber }

    static func listIndent(_ row: TextFirstListRow) -> CGFloat {
        // An indented plain line continues the item a level out: it hangs at that item's text.
        if row.marker == .plain {
            return row.level > 0 ? CGFloat(row.level - 1) * listLevel + markerStep : 0
        }
        return markerColumn(row) + CGFloat(row.level) * listLevel
    }

    /// The width of an item's marker column: one step, or a number's whole label and its gap
    /// when that is wider, so a long number never runs into the indent before it.
    static func markerColumn(_ row: TextFirstListRow) -> CGFloat {
        switch row.marker {
        case .plain: return 0
        case .ordered:
            let label = NSAttributedString(string: row.text, attributes: [.font: numberFont])
            return max(markerStep, (label.size().width + numberGap).rounded(.up))
        case .bullet, .task: return markerStep
        }
    }
    static func quoteIndent(depth: Int) -> CGFloat {
        depth > 0 ? Typography.metric(14) + CGFloat(depth - 1) * Typography.metric(14) : 0
    }
    /// Grows with the text, but always leaves the gap before the item's text in its column.
    static var checkboxSide: CGFloat { min(Typography.metric(18), markerStep - checkboxGap) }
    /// Between a checkbox and its item's text.
    static var checkboxGap: CGFloat { Typography.gutter(8) }
}

final class TextFirstLayoutFragment: NSTextLayoutFragment {
    let block: TextFirstBlockAttribute
    var accent: UIColor = UIColor(Theme.primary)
    /// The controller whose selection decides whether the marker is highlighted. A block
    /// laid out apart for a drag (#449) has none: its offsets are not the note's, so it reads
    /// only a table's sideways scroll and the note's empty last line, given here.
    weak var host: TextFirstEditorController?
    var detached: (tableScroll: @MainActor (Int) -> CGFloat, trailing: TextFirstBlockAttribute?)?
    private var trailingBlock: TextFirstBlockAttribute? {
        MainActor.assumeIsolated { host?.trailingBlock } ?? detached?.trailing
    }
    /// The images of this paragraph: where their glyphs start in it, and the span.
    let imageRuns: [(range: NSRange, span: TextFirstImageSpan)]
    /// The table rows of this paragraph (one, for a row line).
    let tableRuns: [(range: NSRange, span: TextFirstTableRowSpan)]

    init(
        block: TextFirstBlockAttribute, element: NSTextElement, range: NSTextRange?,
        host: TextFirstEditorController?
    ) {
        self.block = block
        self.host = host
        var runs: [(NSRange, TextFirstImageSpan)] = []
        var rows: [(NSRange, TextFirstTableRowSpan)] = []
        if let paragraph = element as? NSTextParagraph {
            let text = paragraph.attributedString
            let all = NSRange(location: 0, length: text.length)
            text.enumerateAttribute(.tfImage, in: all) { value, run, _ in
                if let span = value as? TextFirstImageSpan { runs.append((run, span)) }
            }
            text.enumerateAttribute(.tfTable, in: all) { value, run, _ in
                if let span = value as? TextFirstTableRowSpan { rows.append((run, span)) }
            }
        }
        imageRuns = runs
        tableRuns = rows
        super.init(textElement: element, range: range)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override var topMargin: CGFloat {
        // TextKit reserves the header before measuring and wrapping the code text.
        let label =
            block.codeLanguage
            ?? ((textElement as? NSTextParagraph)?.attributedString.length == 0
                ? trailingBlock?.codeLanguage : nil)
        return super.topMargin + (label?.isEmpty == false ? 16 : 0)
    }

    override var renderingSurfaceBounds: CGRect {
        // Gutter art lives left of the text and code backgrounds span the full width. The
        // empty last line's art may run a line's spacing past the frame TextKit measured, or
        // a whole line when TextKit put that line inside the paragraph's own.
        let spill: CGFloat =
            trailingBlock == nil
            ? 0 : max(8, (misplacedTrailingLine?.height ?? 0) + 8)
        return super.renderingSurfaceBounds.union(
            CGRect(
                x: -layoutFragmentFrame.minX - 24, y: 0,
                width: max(containerWidth, layoutFragmentFrame.width) + 60,
                height: layoutFragmentFrame.height + spill))
    }

    var containerWidth: CGFloat {
        textLayoutManager?.textContainer?.size.width
            ?? (layoutFragmentFrame.width + layoutFragmentFrame.minX)
    }

    private var firstLine: CGRect {
        textLineFragments.first?.typographicBounds ?? CGRect(x: 0, y: 0, width: 0, height: 20)
    }

    /// The first line's baseline in the fragment's coordinates. An empty paragraph and a typed
    /// one place their glyph origin alike, so a marker hung from it does not move when the
    /// first character arrives.
    private var firstBaseline: CGFloat {
        guard let line = textLineFragments.first else { return 16 }
        return line.typographicBounds.minY + line.glyphOrigin.y
    }

    /// A line the block art is drawn against, in the fragment's coordinates: the vertical
    /// extent the art fills, the baseline a marker hangs from, and the font its capitals come
    /// from.
    struct Row {
        let top: CGFloat
        let height: CGFloat
        let baseline: CGFloat
        let font: UIFont
    }

    /// The paragraph's own block, over its first line and the whole fragment except the
    /// note's empty last line, which TextKit lays out at the end of the last paragraph's
    /// fragment: that line is not this paragraph's (its block, if any, is `trailingBlock`).
    var ownRow: Row {
        let font =
            textLineFragments.first.flatMap { line in
                line.attributedString.length > 0
                    ? line.attributedString.attribute(.font, at: 0, effectiveRange: nil)
                        as? UIFont
                    : nil
            } ?? MainActor.assumeIsolated { TextFirstEditorController.bodyFont }
        var height = layoutFragmentFrame.height
        if textLineFragments.count > 1, let last = textLineFragments.last,
            last.characterRange.length == 0
        {
            height = misplacedTrailingLine?.minY ?? last.typographicBounds.minY
        }
        return Row(top: 0, height: height, baseline: firstBaseline, font: font)
    }

    /// Where the note's empty last line belongs when TextKit misplaced it, or nil. Below an
    /// empty paragraph TextKit lays that line out at the default font's metrics, from the
    /// default line height down, inside the paragraph's own line (which a list or heading
    /// makes taller): its art would draw over the paragraph's. It belongs one line further
    /// down, a line as tall as the one above, where the caret and the typed line go.
    private var misplacedTrailingLine: CGRect? {
        guard textLineFragments.count == 2, let first = textLineFragments.first,
            let last = textLineFragments.last, last.characterRange.length == 0,
            last.typographicBounds.minY < first.typographicBounds.maxY - 0.5
        else { return nil }
        let line = first.typographicBounds
        return CGRect(x: 0, y: line.maxY, width: 0, height: line.height)
    }

    /// The empty last line of the note: TextKit lays it out as a zero-length line fragment at
    /// the end of the last paragraph (or as the only one of an empty note), with no text
    /// element of its own. It takes the typing attributes' height and indent.
    private func trailingRow(of trailing: TextFirstBlockAttribute) -> Row? {
        guard let line = textLineFragments.last, line.characterRange.length == 0 else {
            return nil
        }
        let bounds = line.typographicBounds
        let font = MainActor.assumeIsolated {
            trailing.code ? TextFirstStyler.mono : TextFirstEditorController.bodyFont
        }
        // Typed below another paragraph, a line of a block that is not a list carries the
        // paragraph's line spacing above its text (a list's minimum line height already
        // includes it), and its block art fills it. The first line of a note has none.
        let spacing =
            !trailing.isItem && textLineFragments.count > 1
            ? MainActor.assumeIsolated {
                (TextFirstEditorController.baseAttributes[.paragraphStyle]
                    as? NSParagraphStyle)?.lineSpacing ?? 0
            } : 0
        if let moved = misplacedTrailingLine {
            return Row(
                top: moved.minY, height: moved.height + spacing,
                baseline: moved.minY + firstBaseline - firstLine.minY, font: font)
        }
        return Row(
            top: bounds.minY, height: bounds.height + spacing,
            baseline: bounds.minY + line.glyphOrigin.y, font: font)
    }

    /// The note's empty last line as it is drawn, top and height in the fragment's
    /// coordinates (the row its block art fills, where TextKit misplaced it included); nil
    /// when this fragment does not hold it. A block drag reads the row here, so it lifts,
    /// cards and drops where the box is drawn.
    var trailingRowFrame: (top: CGFloat, height: CGFloat)? {
        guard let line = textLineFragments.last, line.characterRange.length == 0 else {
            return nil
        }
        if let trailing = trailingBlock,
            let row = trailingRow(of: trailing)
        {
            return (row.top, row.height)
        }
        let bounds = misplacedTrailingLine ?? line.typographicBounds
        return (bounds.minY, bounds.height)
    }

    /// Adjacent fragments share pixel edges, so the block reads as one surface even at
    /// fractional text baselines. An opaque fill avoids darker overlapping edges.
    private func decorationRect(at point: CGPoint, row: Row, x: CGFloat, width: CGFloat)
        -> CGRect
    {
        // A fragment with no editor (a block drag's off-screen line) draws at the scale of the
        // traits it is drawn under.
        let scale =
            MainActor.assumeIsolated { host?.textView.traitCollection.displayScale }
            ?? UITraitCollection.current.displayScale
        let top = ((point.y + row.top) * scale).rounded(.down) / scale
        let bottom = ((point.y + row.top + row.height) * scale).rounded(.up) / scale
        return CGRect(x: x, y: top, width: width, height: bottom - top)
    }

    override func draw(at pointIn: CGPoint, in context: CGContext) {
        let point = CGPoint(x: pointIn.x - layoutFragmentFrame.minX, y: pointIn.y)
        drawBlockArt(block, row: ownRow, at: point, in: context)
        drawListMarker(at: point, in: context)
        // The empty last line's own block, which no paragraph carries.
        if let trailing = trailingBlock,
            let row = trailingRow(of: trailing)
        {
            drawBlockArt(trailing, row: row, at: point, in: context)
        }
        drawFindMarks(at: point, in: context)
        super.draw(at: pointIn, in: context)
        drawImages(at: point, in: context)
        drawTables(at: point, in: context)
    }

    /// A block's code background, divider and quote bars against `row`.
    private func drawBlockArt(
        _ block: TextFirstBlockAttribute, row: Row, at point: CGPoint, in context: CGContext
    ) {
        if block.code {
            UIColor.secondarySystemBackground.setFill()
            context.fill(
                decorationRect(at: point, row: row, x: point.x - 4, width: containerWidth + 8))
        }
        if let language = block.codeLanguage, !language.isEmpty {
            let label = NSAttributedString(
                string: language,
                attributes: [
                    .font: Typography.codeHeader,
                    .foregroundColor: UIColor.secondaryLabel,
                ])
            let width = max(0, min(label.size().width, containerWidth / 2 - 6))
            let paragraph = NSMutableParagraphStyle()
            paragraph.lineBreakMode = .byTruncatingTail
            let bounded = NSMutableAttributedString(attributedString: label)
            bounded.addAttribute(
                .paragraphStyle, value: paragraph,
                range: NSRange(location: 0, length: bounded.length))
            bounded.draw(
                in: CGRect(
                    x: point.x + containerWidth - width - 6,
                    y: point.y + row.top + 2, width: width, height: label.size().height))
        }
        if block.divider {
            let y = point.y + row.top + row.height / 2
            UIColor.opaqueSeparator.setStroke()
            context.setLineWidth(1)
            context.move(to: CGPoint(x: point.x, y: y))
            context.addLine(to: CGPoint(x: point.x + containerWidth, y: y))
            context.strokePath()
        }
        if block.quoteDepth > 0 {
            UIColor.opaqueSeparator.setFill()
            for i in 0..<block.quoteDepth {
                let step = Typography.metric(14)
                let x = point.x + 2 + CGFloat(i) * step
                context.fill(decorationRect(at: point, row: row, x: x, width: 3))
            }
        }
    }

}

/// Hands TextKit a `TextFirstLayoutFragment` for every paragraph that draws something.
final class TextFirstLayoutDelegate: NSObject, NSTextLayoutManagerDelegate {
    weak var host: TextFirstEditorController?
    /// What a stack laid out apart from the editor reads instead (`TextFirstLayoutFragment`).
    var detached: (tableScroll: @MainActor (Int) -> CGFloat, trailing: TextFirstBlockAttribute?)?

    func textLayoutManager(
        _ textLayoutManager: NSTextLayoutManager,
        textLayoutFragmentFor location: NSTextLocation,
        in textElement: NSTextElement
    ) -> NSTextLayoutFragment {
        // An empty paragraph is the whole of an empty note: its line is the empty last line.
        if let paragraph = textElement as? NSTextParagraph {
            let text = paragraph.attributedString
            let block =
                text.length > 0
                ? text.attribute(.tfBlock, at: 0, effectiveRange: nil)
                    as? TextFirstBlockAttribute
                : nil
            // Every paragraph: a find mark can land on any of them, and a fragment already laid
            // out is not rebuilt when the first mark arrives.
            let fragment = TextFirstLayoutFragment(
                block: block ?? TextFirstBlockAttribute(), element: textElement,
                range: textElement.elementRange, host: host)
            fragment.detached = detached
            return fragment
        }
        return NSTextLayoutFragment(textElement: textElement, range: textElement.elementRange)
    }

    /// Never between a list item's marker unit and its text: an attachment is a break
    /// opportunity (UAX #14 class CB), so a first word wider than the row would leave the marker
    /// alone on its row. The word wraps by character beside the marker instead.
    func textLayoutManager(
        _ textLayoutManager: NSTextLayoutManager, shouldBreakLineBefore location: NSTextLocation,
        hyphenating: Bool
    ) -> Bool {
        guard
            let storage = (textLayoutManager.textContentManager as? NSTextContentStorage)?
                .textStorage
        else { return true }
        let offset = textLayoutManager.offset(
            from: textLayoutManager.documentRange.location, to: location)
        return
            !(offset > 0 && offset <= storage.length
            && storage.attribute(.tfListMarker, at: offset - 1, effectiveRange: nil) != nil)
    }
}
