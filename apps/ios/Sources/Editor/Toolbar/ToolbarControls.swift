import SwiftUI

/// Metrics for the keyboard accessory toolbar, in one place so the height can
/// never drift between the SwiftUI view, the container frame, and
/// `intrinsicContentSize`. Spec: docs/spec/editor.md → "Markdown toolbar".
///
/// Every size follows the text size up to xxxL and stops there (`Typography.cappedScaled`): a
/// bar that grew past that would take the screen from the note, so beyond xxxL the controls
/// give the Large Content Viewer on a long press instead (`futoLargeContent`). The values
/// below are the sizes at the default text size.
@MainActor
enum ToolbarMetrics {
    /// Height of the whole accessory band, deliberately TALLER than the capsule
    /// it contains — the surrounding air is what makes the capsule read as
    /// floating. `barHeight - capsuleHeight` is intentional, not a safe-area bug.
    static var barHeight: CGFloat { Typography.cappedScaled(56) }
    static var capsuleHeight: CGFloat { Typography.cappedScaled(40) }
    /// Air between the capsules and the screen edges.
    static var capsuleGap: CGFloat { Typography.cappedScaled(8) }
    static var buttonHeight: CGFloat { Typography.cappedScaled(36) }
    /// Also the unit the peek snap is computed in.
    static var buttonWidth: CGFloat { Typography.cappedScaled(44) }
    /// Inset from the capsule's rounded ends to the first/last icon.
    static var contentPad: CGFloat { Typography.cappedScaled(10) }
    static var separatorHeight: CGFloat { Typography.cappedScaled(20) }
    /// A button's icon or text.
    static var iconSize: CGFloat { Typography.cappedScaled(17) }
}

private struct ToolbarIconButton: View {
    let item: ToolbarItemSpec
    let label: String
    var foreground: Color = .primary
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: item.sfSymbol)
                .font(.system(size: ToolbarMetrics.iconSize, weight: .medium))
                .foregroundStyle(foreground)
                .frame(width: ToolbarMetrics.buttonWidth, height: ToolbarMetrics.buttonHeight)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .futoLargeContent(label, systemImage: item.sfSymbol)
    }
}

extension View {
    /// The Large Content Viewer for a control that stops growing at xxxL: a long press shows
    /// its label and icon large, as the system's own tab and tool bars do.
    @ViewBuilder
    func futoLargeContent(_ label: String, systemImage: String?) -> some View {
        if let systemImage {
            accessibilityShowsLargeContentViewer { Label(label, systemImage: systemImage) }
        } else {
            accessibilityShowsLargeContentViewer { Text(label) }
        }
    }
}

/// Floating-control material: Liquid Glass on iOS 26 (what Safari's own keyboard
/// accessory controls use), the closest chrome material below it.
extension View {
    @ViewBuilder
    func futoToolbarGlass() -> some View {
        if #available(iOS 26.0, *) {
            self.glassEffect(.regular, in: .capsule)
        } else {
            self.background(.regularMaterial, in: Capsule())
        }
    }
}

struct KeyboardDismissCapsule: View {
    let label: String
    let action: () -> Void

    var body: some View {
        ToolbarIconButton(
            item: ToolbarSpec.dismiss, label: label, foreground: .secondary, action: action
        )
        .frame(width: ToolbarMetrics.capsuleHeight, height: ToolbarMetrics.capsuleHeight)
        .clipShape(.capsule)
        .futoToolbarGlass()
    }
}

struct KeyboardDismissAccessoryView: View {
    @ObservedObject var toolbarLocalization: EditorToolbarLocalization
    let action: () -> Void

    var body: some View {
        HStack(spacing: ToolbarMetrics.capsuleGap) {
            Spacer(minLength: 0)
            KeyboardDismissCapsule(
                label: toolbarLocalization.localization.localizedText(
                    ToolbarSpec.dismiss.localizationPath),
                action: action
            )
        }
        .padding(.horizontal, ToolbarMetrics.capsuleGap)
        .frame(height: ToolbarMetrics.barHeight)
    }
}
