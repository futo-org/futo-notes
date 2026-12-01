import SwiftUI

/// The find bar. Its controls follow the text size up to xxxL and stop there (a bar that kept
/// growing would take the screen from the note); beyond that they give the Large Content
/// Viewer on a long press. When the row no longer fits the width, the buttons drop under the
/// field.
struct FindInNoteBar: View {
    @Binding var query: String
    let label: String
    let onQueryChange: (String) -> Void
    let onStep: (Int) -> Void
    let onClose: () -> Void

    @Environment(\.localization) private var localization
    /// Read so a change of text size re-reads the metrics below.
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @FocusState private var fieldFocused: Bool

    private var rowHeight: CGFloat { Typography.cappedScaled(46) }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Typography.cappedScaled(8)) {
                closeButton
                queryField
                stepper
            }
            VStack(spacing: Typography.cappedScaled(8)) {
                queryField
                HStack(spacing: Typography.cappedScaled(8)) {
                    closeButton
                    Spacer(minLength: 0)
                    stepper
                }
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .task { fieldFocused = true }
    }

    private var closeButton: some View {
        Button(action: onClose) {
            Image(systemName: "checkmark")
                .font(.system(size: Typography.cappedScaled(18), weight: .semibold))
                .frame(width: rowHeight, height: rowHeight)
                .foregroundStyle(.white)
                .background(Theme.primary, in: Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(localization.localizedText("editor.find.close"))
        .futoLargeContent(localization.localizedText("editor.find.close"), systemImage: "checkmark")
    }

    private var queryField: some View {
        HStack(spacing: Typography.cappedScaled(7)) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: Typography.cappedScaled(17), weight: .medium))
                .foregroundStyle(.secondary)

            // A find query is matched literally against note text, so the
            // keyboard must not shape it: autocapitalization turned typed
            // "example" into "Example" on device, and autocorrect can
            // silently rewrite a query into one that matches nothing.
            TextField(localization.localizedText("editor.find.queryHint"), text: $query)
                .textFieldStyle(.plain)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($fieldFocused)
                .submitLabel(.search)
                .onSubmit { onStep(1) }
                .onChange(of: query) { _, value in onQueryChange(value) }
                .onKeyPress(.return, phases: .down) { press in
                    guard press.modifiers.contains(.shift) else { return .ignored }
                    onStep(-1)
                    return .handled
                }
                .accessibilityLabel(localization.localizedText("editor.find.queryLabel"))

            Text(label)
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .fixedSize()

            if !query.isEmpty {
                Button {
                    query = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.tertiary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(localization.localizedText("editor.find.clearQuery"))
                .futoLargeContent(
                    localization.localizedText("editor.find.clearQuery"),
                    systemImage: "xmark.circle.fill")
            }
        }
        .padding(.horizontal, Typography.cappedScaled(12))
        .frame(maxWidth: .infinity, minHeight: rowHeight)
        .background(Theme.surface, in: Capsule())
    }

    private var stepper: some View {
        HStack(spacing: 0) {
            Button {
                onStep(-1)
            } label: {
                Image(systemName: "chevron.up")
                    .frame(width: Typography.cappedScaled(42), height: rowHeight)
            }
            .accessibilityLabel(localization.localizedText("editor.find.previousMatch"))
            .futoLargeContent(
                localization.localizedText("editor.find.previousMatch"), systemImage: "chevron.up")

            Button {
                onStep(1)
            } label: {
                Image(systemName: "chevron.down")
                    .frame(width: Typography.cappedScaled(42), height: rowHeight)
            }
            .accessibilityLabel(localization.localizedText("editor.find.nextMatch"))
            .futoLargeContent(
                localization.localizedText("editor.find.nextMatch"), systemImage: "chevron.down")
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .background(Theme.surface, in: Capsule())
    }
}
