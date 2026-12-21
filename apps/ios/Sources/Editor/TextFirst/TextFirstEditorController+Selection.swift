import UIKit

extension TextFirstEditorController {
    func engineRange(_ range: EditorByteRange) throws -> NSRange {
        let start = try mirror.byteToUtf16(byte: range.start)
        let end = try mirror.byteToUtf16(byte: range.end)
        return NSRange(location: Int(start), length: Int(end - start))
    }

    func applySelectionChange(_ change: EditorSelectionChange, operation: String) throws {
        recordEngineOperation(operation)
        guard change.revision == rev else {
            try adoptEngineSelection(operation: operation)
            return
        }
        writesDelimiterRow = change.writesDelimiterRow
        setSelection(try engineRange(change.selection))
    }

    func adoptEngineSelection(operation: String) throws {
        var current = try session.currentSelection()
        if current.revision != rev {
            drainCoordinatedChanges()
            current = try session.currentSelection()
            guard current.revision == rev else {
                reloadFromEngine()
                return
            }
        }
        try applySelectionChange(current, operation: operation)
        syncToolbar()
        refreshCompletion()
        onAccepted?()
        checkDivergence()
    }

    /// A tap inside marked text moves the caret within it, as a keyboard move does: the input
    /// method keeps its word marked, so ending the composition here would write the word twice.
    func selectInComposition(_ selected: NSRange, marked: NSRange) {
        do {
            try session.selectInCompositionUtf16(expected: rev, range: Self.range(selected))
            if selected.location < marked.location || NSMaxRange(selected) > NSMaxRange(marked) {
                finishComposition()
            }
        } catch {
            recover(error, context: "composition selection")
        }
    }

    func acceptEngineResult(
        _ change: EditorViewChange?, operation: String,
        platform: (range: NSRange, text: String)? = nil
    ) throws {
        guard let change else {
            if let platform { try reconcile(nil, inserted: "", platform: platform) }
            try adoptEngineSelection(operation: operation)
            return
        }
        try accept(change, platform: platform, operation: operation)
    }

    func setSelection(_ range: NSRange) {
        engineSelection = range
        selectAllClipped = false
        guard NSMaxRange(range) <= storage.length else { return }
        // A selection too large for UIKit to highlight is shown as the stretch around the
        // viewport (see +SelectAll).
        var shown = range
        if range.length > Self.clipSelectionAbove {
            selectAllClipped = true
            shown = clippedWindow(of: range)
        }
        guard textView.selectedRange != shown else { return }
        applying += 1
        textView.selectedRange = shown
        applying -= 1
    }

}
