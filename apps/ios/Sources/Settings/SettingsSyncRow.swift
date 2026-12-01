import SwiftUI

/// The "Sync" row of Settings: icon, label with status, and the SYNCED / LOCAL badge side by side;
/// stacked at the accessibility sizes, where beside each other they squeeze the text into a word
/// a line.
struct SettingsSyncRow: View {
    @EnvironmentObject private var sync: SyncManager
    @Environment(\.localization) private var localization
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let icon = Image(systemName: sync.connected ? "checkmark.icloud.fill" : "icloud")
            .font(.title3)
            .foregroundStyle(Theme.primary)
        let text = VStack(alignment: .leading, spacing: 2) {
            Text(localization.localizedText("settings.sync.label"))
                .foregroundStyle(.primary)
            Text(
                sync.connected
                    ? sync.localizedStatus(localization)
                    : localization.localizedText("settings.sync.localDescription")
            )
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
        }
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 12) {
                    icon
                    badge
                }
                text
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } else {
            HStack(spacing: 12) {
                icon
                text
                Spacer()
                badge
            }
        }
    }

    /// SYNCED / LOCAL pill.
    private var badge: some View {
        Text(
            sync.connected
                ? localization.localizedText("settings.sync.syncedBadge")
                : localization.localizedText("settings.sync.localBadge")
        )
        .font(.caption2.bold())
        // One line at its natural width: the word is never broken across lines.
        .lineLimit(1)
        .fixedSize(horizontal: true, vertical: false)
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .foregroundStyle(sync.connected ? Color.green : Color.secondary)
        .background(
            (sync.connected ? Color.green : Color.secondary).opacity(0.15),
            in: Capsule())
    }
}
