import SwiftUI

/// Why a Full reset failed, as its alert tells it. `incomplete` is the reset that removed
/// what it could: the alert counts the notes left (`nil` when a folder left could not be
/// read) and says what to do.
enum FullResetFailure: Equatable {
    case failed
    case incomplete(notesLeft: UInt32?)

    init(_ error: Error) {
        if case NoteError.ResetIncomplete(let notesLeft, _) = error {
            self = .incomplete(notesLeft: notesLeft)
        } else {
            self = .failed
        }
    }
}

/// The alert a failed Full reset leaves up until it is closed.
struct FullResetFailureAlert: ViewModifier {
    @Binding var failure: FullResetFailure?
    let localization: Localization

    func body(content: Content) -> some View {
        content
            .alert(
                title,
                isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })
            ) {
                Button(localization.localizedText("common.actions.close"), role: .cancel) {}
            } message: {
                if let message { Text(message) }
            }
            // While it is up, its DismissDialog is all a person can reach.
            .background {
                if failure != nil {
                    Color.clear.puppetVerbs(modal: true) {
                        [
                            PuppetVerbs.Verb(
                                "DismissDialog", controls: ["common.actions.close"]
                            ) { failure = nil }
                        ]
                    }
                }
            }
    }

    private var title: String {
        guard case .incomplete = failure else {
            return localization.localizedText("settings.danger.failed")
        }
        return localization.localizedText("settings.danger.incomplete.title")
    }

    private var message: String? {
        guard case .incomplete(let notesLeft) = failure else { return nil }
        // An unknown count reads as the =0 line, which names no number.
        let left = localization.localizedText(
            "settings.danger.incomplete.notesLeft", arguments: ["count": Int(notesLeft ?? 0)])
        return [
            left,
            localization.localizedText("settings.danger.incomplete.ios.cause"),
            localization.localizedText("settings.danger.incomplete.ios.steps"),
        ].joined(separator: "\n\n")
    }
}
