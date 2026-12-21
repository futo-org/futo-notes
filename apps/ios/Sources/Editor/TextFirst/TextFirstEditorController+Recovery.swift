import UIKit

// What happens when the engine refuses or fails a call: the view shows the engine's text again.

extension TextFirstEditorController {
    /// Throw away the view's text and show the engine's (a failed or refused call left them
    /// unequal, or the engine changed under us).
    func reloadFromEngine() {
        do {
            try endEngineComposition()
            let display = try session.displayText()
            mirror.reset(display: display)
            mirrorLength = display.utf16.count
            engineComposing = false
            pendingEdit = nil
            applying += 1
            textView.unmarkText()
            storage.setAttributedString(
                NSAttributedString(string: display, attributes: Self.baseAttributes))
            applying -= 1
            styledThrough = 0
            styleFirstScreen()
            try adoptEngineSelection(operation: "reload")
        } catch {
            onFailure?(error)
        }
    }

    /// The view's marked text is about to be dropped; the engine's composition goes with it,
    /// or every later input would be taken as committing it (and refused with it).
    private func endEngineComposition() throws {
        rev = try session.revision()
        if try session.composition() != nil {
            _ = try session.cancelComposition(expected: rev)
        }
    }

    /// A refused engine call. The view may be ahead of the engine, so show the engine's text,
    /// and its selection: the call changed neither, and the view's selection is wherever the
    /// dropped edit left it (it can fall inside a character).
    func recover(_ error: Error, context: String) {
        print("text-first: \(context) failed: \(error)")
        if verifyDivergence { recoveries.append("\(context): \(error)") }
        reloadFromEngine()
    }
}
