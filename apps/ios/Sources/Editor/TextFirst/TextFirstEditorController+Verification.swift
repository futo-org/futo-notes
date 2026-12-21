import UIKit

extension TextFirstEditorController {
    func recordEngineOperation(_ operation: String) {
        #if DEBUG
            if verifySelection { lastEngineOperation = operation }
        #endif
    }

    func checkDivergence() {
        #if DEBUG
            guard verifySelection || verifyDivergence,
                !selectionCheckDeferred, let attached, !engineComposing,
                textView.markedTextRange == nil, cellEditor?.field.markedTextRange == nil
            else { return }
            do {
                let current = try attached.currentSelection()
                guard current.revision == rev else { return }
                let selection = try engineRange(current.selection)
                let shown =
                    cellEditor.map { $0.shifted($0.field.selectedRange) } ?? effectiveSelection
                if verifySelection, engineSelection != selection || shown != selection {
                    preconditionFailure(
                        "Caret diverged from engine: shown=\(shown) mirror=\(engineSelection) engine=\(selection); revision=\(rev) engineRevision=\(current.revision); lastOperation=\(lastEngineOperation)"
                    )
                }
                guard verifyDivergence else { return }
                let engine = mirror.text()
                let display = try attached.displayText()
                guard try attached.revision() == rev else { return }
                if !engine.isSameUtf16(as: storage.string) {
                    divergences.append(
                        "view differs from the engine's display (\(storage.length) vs \(mirrorLength))"
                    )
                }
                if !display.isSameUtf16(as: engine) {
                    divergences.append("mirror differs from the session's display")
                }
            } catch {
                preconditionFailure("Engine selection verification failed: \(error)")
            }
        #endif
    }
}
