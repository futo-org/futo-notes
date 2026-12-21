import UIKit

/// A cell-sized field on the SAME engine session as the note. Typing works as in the note
/// (`+Input.swift`): UIKit applies the key, the change is reported to the engine afterwards in
/// display coordinates (the field's anchor plus the field's offset), and the field's text is
/// rewritten only when what the engine holds over the field's extent differs from what it shows.
/// The field keeps the spaces typed at the cell's edges (the engine's cell content excludes
/// them). Paste, cut, Undo, toolbar formats and table commands are the engine's; the field
/// follows. The toolbar's hide-keyboard item returns to the note.
final class TextFirstCellField: TextFirstMarkedTextView {
    weak var editor: TextFirstCellEditor?
    private lazy var engineUndo = TextFirstCellUndoManager(field: self)

    override func unmarkText() {
        super.unmarkText()
        editor?.platformUnmarked()
    }

    override func insertText(_ text: String) {
        if !updatingMarkedText { editor?.prepareCompositionCommit(text) }
        super.insertText(text)
    }

    override func replace(_ range: UITextRange, withText text: String) {
        if !updatingMarkedText { editor?.prepareCompositionCommit(text) }
        super.replace(range, withText: text)
    }
    override var undoManager: UndoManager? { engineUndo }
    override func copy(_ sender: Any?) { editor?.copy() }
    override func cut(_ sender: Any?) { editor?.cut() }
    override func paste(_ sender: Any?) { editor?.paste() }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)) { return UIPasteboard.general.hasStrings }
        return super.canPerformAction(action, withSender: sender)
    }
    /// Backspace in an empty cell is the note's Backspace key first: right after a typed
    /// delimiter row's finishing keystroke it takes that keystroke back (the engine says when).
    override func deleteBackward() {
        if text.isEmpty, markedTextRange == nil, editor?.backspaceLeavesCell() == true { return }
        super.deleteBackward()
    }
    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if let key = presses.first?.key, key.keyCode == .keyboardTab, markedTextRange == nil,
            editor?.tab(back: key.modifierFlags.contains(.shift)) == true
        {
            return
        }
        super.pressesBegan(presses, with: event)
    }
}
