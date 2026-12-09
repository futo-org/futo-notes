import UIKit

// A table's rows are hidden text drawn as cells, so a table that ends the note has no line after
// it to tap or type into: UIKit would put a tap below it on its last row. A tap in the empty space
// below such a table opens a line after it (the engine's OpenLineAfterTable), as for a code block
// (TextFirstEditorController+CodeBlockEdges.swift) and on Android.

extension TextFirstEditorController {
    /// Whether `p` (text view coordinates) is in the empty space below a table that ends the note:
    /// the note's last line is one of its rows, or a header-only table's delimiter row.
    func tableEndsNote(below p: CGPoint) -> Bool {
        guard storage.length > 0, let manager = textView.textLayoutManager,
            let shown = manager.textViewportLayoutController.viewportRange,
            // Only an end on screen is asked about, as for a code block's edge.
            manager.offset(from: manager.documentRange.location, to: shown.endLocation)
                >= storage.length
        else { return false }
        let text = storage.string as NSString
        // A line break at the end leaves an empty last line, which takes the tap as any line does.
        if [10, 13].contains(text.character(at: text.length - 1)) { return false }
        let line = text.paragraphRange(for: NSRange(location: text.length - 1, length: 0))
        let table =
            storage.attribute(.tfTable, at: line.location, effectiveRange: nil) != nil
            || storage.attribute(.tfTableDelimiter, at: line.location, effectiveRange: nil) != nil
        guard table, let last = lastFragment() else { return false }
        return p.y > inset.top + last.layoutFragmentFrame.maxY
    }

    /// Close any open cell, then open the line after the table that ends the note, the caret on
    /// it. The engine finds the table from the note's end, read after the cell's marked text is
    /// committed.
    func openLineAfterTable() {
        _ = closeOpenCell()
        let end = UInt64(storage.length)
        runCommand("table edge") { session, expected in
            try session.blockCommandUtf16(
                expected: expected, range: EditorUtf16Range(start: end, end: end),
                command: .openLineAfterTable)
        }
    }
}
