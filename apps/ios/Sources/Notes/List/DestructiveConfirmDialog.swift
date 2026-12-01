import SwiftUI

/// Toggles state without the implicit full-screen-cover transition, so the
/// centered card appears like a system alert instead of sliding up.
func presentWithoutAnimation(_ mutate: () -> Void) {
    var transaction = Transaction()
    transaction.disablesAnimations = true
    withTransaction(transaction, mutate)
}

/// The card of an alert-look-alike dialog: the system alert's 270 pt wide, and at accessibility
/// sizes as wide as the screen allows, scrolling when its content is taller than the screen
/// (the keyboard included) rather than clipping it.
struct AlertCard<Content: View>: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    @ViewBuilder let content: Content

    var body: some View {
        ViewThatFits(in: .vertical) {
            card
            ScrollView { card }
                .scrollBounceBehavior(.basedOnSize)
        }
        .frame(width: typeSize.isAccessibilitySize ? nil : 270)
        .frame(maxWidth: typeSize.isAccessibilitySize ? 420 : 270)
        .padding(.horizontal, typeSize.isAccessibilitySize ? 20 : 0)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14))
    }

    private var card: some View {
        VStack(spacing: 0) { content }
    }
}

/// An alert's Cancel | action row. Side by side with a divider between; stacked, action first
/// under Cancel, at accessibility sizes, where two labels cannot share a line.
/// Each button's label carries the row height itself (`AlertRowHeight`), so the whole row
/// is the tap target.
struct AlertButtonRow<Cancel: View, Action: View>: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    @AlertRowHeight private var rowHeight
    @ViewBuilder let cancel: Cancel
    @ViewBuilder let action: Action

    var body: some View {
        if typeSize.isAccessibilitySize {
            VStack(spacing: 0) {
                action
                Divider()
                cancel
            }
        } else {
            HStack(spacing: 0) {
                cancel
                Divider()
                    .frame(height: rowHeight)
                action
            }
        }
    }
}

/// The 44 pt an alert's button row is tall, growing with the text.
@propertyWrapper
struct AlertRowHeight: DynamicProperty {
    @ScaledMetric private var height: CGFloat = 44
    var wrappedValue: CGFloat { height }
}

/// Alert-look-alike card for destructive confirmations, hosted in a transparent
/// `fullScreenCover`. Unlike `.confirmationDialog`, it is always centered and
/// never anchors an arrow to an unrelated row on a regular-width device.
/// `destructiveLabelKey` is the destructive button's catalog key, so its row reads
/// `→ ConfirmDialog`. `onDestructive` is the whole act: the `ConfirmDialog` verb answers once
/// it has finished, so its receipt shows what confirming did.
struct DestructiveConfirmDialog: View {
    let message: String
    let destructiveLabelKey: String
    let onCancel: () -> Void
    let onDestructive: () async -> Void
    @Environment(\.localization) private var localization
    @AlertRowHeight private var rowHeight

    var body: some View {
        ZStack {
            Color.black.opacity(0.2)
                .ignoresSafeArea()
            AlertCard {
                Text(message)
                    .font(.headline)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 16)
                    .padding(.top, 19)
                    .padding(.bottom, 16)
                Divider()
                AlertButtonRow {
                    Button(action: onCancel) {
                        Text(localization.localizedText("common.actions.cancel"))
                            .fontWeight(.semibold)
                            .multilineTextAlignment(.center)
                            .frame(maxWidth: .infinity, minHeight: rowHeight)
                    }
                } action: {
                    Button(role: .destructive) {
                        Task { await onDestructive() }
                    } label: {
                        Text(localization.localizedText(destructiveLabelKey))
                            .foregroundStyle(Theme.danger)
                            .multilineTextAlignment(.center)
                            .frame(maxWidth: .infinity, minHeight: rowHeight)
                    }
                }
            }
        }
        // While it is up it is all a person can reach.
        .puppetVerbs(modal: true) {
            [
                PuppetVerbs.Verb("ConfirmDialog", controls: [destructiveLabelKey]) {
                    await onDestructive()
                },
                PuppetVerbs.Verb("DismissDialog", controls: ["common.actions.cancel"]) {
                    onCancel()
                },
            ]
        }
    }
}
