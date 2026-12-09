import SwiftUI

/// Sync settings + actions sheet.
///
/// With hosted sync compiled in this leads with "Log in with FUTO" and
/// discloses today's self-hosted fields below it; with the flag off it IS
/// today's self-hosted screen and nothing else exists (ADR 0003, decision 13).
/// Either way `SyncManager` owns post-cycle projection for every trigger.
struct SyncView: View {
    @EnvironmentObject private var sync: SyncManager
    @EnvironmentObject private var store: NotesStore
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var navigation: AppNavigation
    @Environment(\.localization) private var localization
    /// Your server, Access and the screens they push (agent pairing), for as
    /// long as this sheet is up.
    @StateObject private var pairing: PairingModel

    init(sync: SyncManager) {
        _pairing = StateObject(wrappedValue: PairingModel.live(sync: sync))
    }

    var body: some View {
        NavigationStack(path: $navigation.syncPath) {
            Group {
                // The hosted screen owns its Form: the scanner it pushes has to be
                // declared outside the Form's rows to be pushed at all.
                if HostedSyncBuild.isEnabled {
                    HostedSyncSections(notesRoot: store.notesRoot.path, store: store, sync: sync)
                } else {
                    Form {
                        SelfHostedSyncSections()
                        NotesFolderSection()
                    }
                }
            }
            // Declared outside every Form: a push from a Form row's own
            // destination is handed to each row (HostedSyncSections).
            .navigationDestination(for: SyncRoute.self) { route in
                switch route {
                case .pair: PairAgentView(session: pairing.session)
                case .access: DevicesAccessView()
                case .agent(let id): AgentAccessView(sessionID: id)
                }
            }
            .navigationTitle(localization.localizedText("sync.heading"))
            .navigationBarTitleDisplayMode(.inline)
            .tint(Theme.primary)
            .toolbar {
                if !navigation.syncSheetLocked {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button(localization.localizedText("common.actions.done")) { dismiss() }
                    }
                }
            }
        }
        .interactiveDismissDisabled(navigation.syncSheetLocked)
        // The wizard's confirmations (a copied recovery key) are transient
        // banners, and a banner attached to the presenting screen renders
        // BEHIND this sheet — invisible. It belongs to whatever is on top.
        .transientMessageBanner(store)
        // The hosted session ended under a pushed Devices & access screen (this
        // device removed, or its sign-in refused): back to the sheet's root,
        // which reads the signed-out state.
        .onReceive(NotificationCenter.default.publisher(for: .hostedSessionChanged)) { _ in
            navigation.syncPath = []
        }
        .environmentObject(pairing)
    }
}

/// Which on-disk folder this install reads/writes. Surfaced so a "synced but no
/// notes" report is self-diagnosing: distinct app installs (dev vs release vs
/// custom bundle ids) use SEPARATE sandboxes, so notes pulled by one install
/// never appear in another. This row makes the active sandbox visible at a glance.
struct NotesFolderSection: View {
    @EnvironmentObject private var store: NotesStore
    @Environment(\.localization) private var localization

    var body: some View {
        Section(localization.localizedText("sync.notesFolderSection")) {
            Text(store.notesRoot.path)
                .font(.caption2)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
        }
    }
}
