import SwiftUI

/// Whether the engine's last save attempt failed: the draft is still in memory and still
/// being retried (a failure never pauses input).
@MainActor
final class TextFirstSaveModel: ObservableObject {
    @Published var failed = false
    @Published var parkedId: String?
}

/// Persistent save feedback that leaves the editor usable while the user decides: retry now,
/// or discard the unsaved edits (after a confirmation). Mirrors Android's `TextFirstSaveError`.
struct TextFirstSaveBanner: View {
    @ObservedObject var model: TextFirstSaveModel
    let localization: Localization
    let retry: () -> Void
    let discard: () -> Void

    var body: some View {
        if model.failed {
            VStack(alignment: .leading, spacing: 2) {
                Text(localization.localizedText("notes.save.failedPending"))
                    .font(.caption)
                    .foregroundStyle(Theme.danger)
                    .accessibilityIdentifier("text-first-save-error")
                HStack {
                    Button(localization.localizedText("notes.save.retry"), action: retry)
                        .accessibilityIdentifier("text-first-save-retry")
                    Button(
                        localization.localizedText("notes.save.discard"), role: .destructive,
                        action: discard
                    )
                    .accessibilityIdentifier("text-first-save-discard")
                }
                .font(.callout)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.bottom, 4)
            .accessibilityElement(children: .contain)
            // Android's names (TextFirstSaveError.kt). Discard asks first, as the button does.
            .puppetVerbs {
                [
                    PuppetVerbs.Verb("RetrySave", controls: ["notes.save.retry"]) { retry() },
                    PuppetVerbs.Verb("DiscardEdits", controls: ["notes.save.discard"]) {
                        discard()
                    },
                ]
            }
        } else if let id = model.parkedId {
            VStack(alignment: .leading, spacing: 2) {
                Text(localization.localizedText("notes.save.conflictCopy"))
                Text(verbatim: id)
            }
            .font(.caption)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.bottom, 4)
        }
    }
}

/// The question the banner's Discard asks before the unsaved edits are lost.
struct TextFirstDiscardQuestion: ViewModifier {
    @Binding var isPresented: Bool
    let localization: Localization
    let discard: () -> Void

    func body(content: Content) -> some View {
        content
            .alert(
                localization.localizedText("notes.save.discardQuestion"),
                isPresented: $isPresented
            ) {
                Button(localization.localizedText("notes.save.discard"), role: .destructive) {
                    discard()
                }
                Button(localization.localizedText("common.actions.cancel"), role: .cancel) {}
            } message: {
                Text(localization.localizedText("notes.save.discardWarning"))
            }
            // While it asks, its ConfirmDialog or DismissDialog is all a person can reach.
            .background {
                if isPresented {
                    Color.clear.puppetVerbs(modal: true) {
                        [
                            PuppetVerbs.Verb("ConfirmDialog", controls: ["notes.save.discard"]) {
                                isPresented = false
                                discard()
                            },
                            PuppetVerbs.Verb(
                                "DismissDialog", controls: ["common.actions.cancel"]
                            ) {
                                isPresented = false
                            },
                        ]
                    }
                }
            }
    }
}
