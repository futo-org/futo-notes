import SwiftUI

/// Today's self-hosted sync surface: server URL and password, connect / sync /
/// disconnect, and live status.
///
/// Extracted from `SyncView` unchanged so there is exactly one of it. A build
/// with hosted sync off renders these sections directly; a build with it on
/// discloses these same sections behind "Use my own server", rather than a
/// second copy that could drift from them (parent spec user story 34).
struct SelfHostedSyncSections: View {
    @EnvironmentObject private var sync: SyncManager
    @EnvironmentObject private var store: NotesStore
    @Environment(\.localization) private var localization

    /// Seeded from the Keychain so the masked field reflects the REAL saved
    /// password (its true length), not a fixed placeholder — and so a manual
    /// reconnect resubmits the correct password instead of a stale default.
    /// Empty when nothing is stored (first connect / after disconnect). Because
    /// this view is built afresh each time the Sync sheet is presented, this
    /// initializer re-runs and re-seeds on every open. Only used on the
    /// not-connected reconnect path — the field is hidden once connected (the
    /// in-memory Rust session already holds the unwrapped vault key; `Sync Now`
    /// ignores it).
    @State private var password = Keychain.syncPassword ?? ""

    var body: some View {
        Group {
            Section(
                localization.localizedText(
                    pairingShown ? "sync.serverInfo.heading" : "sync.serverSection")
            ) {
                // Once connected the server URL is LOCKED (sync.md) — an
                // edit here writes straight through @Published→UserDefaults
                // (disconnect() never resets it) and would silently feed
                // the next connectAndSync/healCollectionGone. Mirrors
                // Android's `enabled = !sync.connected` (SyncScreen.kt).
                // Dimmed while disabled so it reads as non-editable — a
                // disabled TextField keeps primary-colored text otherwise.
                TextField(localization.localizedText("sync.serverUrl"), text: $sync.serverURL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .keyboardType(.URL)
                    .disabled(sync.connected)
                    .foregroundStyle(sync.connected ? .secondary : .primary)
                    // The section's verbs, on its one row that is always there.
                    .puppetVerbs { puppetVerbs }
                // Only relevant before connecting: once connected the Rust
                // session holds the vault key and Sync Now ignores this field.
                if !sync.connected {
                    SecureField(localization.localizedText("sync.password"), text: $password)
                }
                if pairingShown { ServerInfoRows() }
            }

            // Before connecting, point the user at how to get a server
            // (sync.md): a link to the FUTO Notes server repo.
            if !sync.connected {
                Section {
                    Link(
                        destination: URL(
                            string: "https://gitlab.futo.org/futo-notes/futo-notes-server")!
                    ) {
                        Label(
                            localization.localizedText("sync.serverSetupLink"),
                            systemImage: "arrow.up.forward.square"
                        )
                        .font(.subheadline)
                    }
                }
            }

            Section {
                Button {
                    Task {
                        if sync.connected {
                            await sync.syncNow()
                        } else {
                            await sync.connectAndSync(
                                notesRoot: store.notesRoot.path, password: password)
                        }
                    }
                } label: {
                    Label(
                        sync.connected
                            ? localization.localizedText("sync.syncNow")
                            : localization.localizedText("sync.connectAndSync"),
                        systemImage: "arrow.triangle.2.circlepath")
                }
                .disabled(sync.busy)

                if sync.connected {
                    Button(role: .destructive) {
                        Task { await sync.disconnect() }
                    } label: {
                        Label(
                            localization.localizedText("sync.disconnect"),
                            systemImage: "xmark.circle"
                        )
                    }
                    .disabled(sync.busy)
                }
            }

            Section(localization.localizedText("sync.statusSection")) {
                HStack {
                    if sync.busy { ProgressView() }
                    Text(sync.localizedStatus(localization))
                        .foregroundStyle(sync.connected ? .primary : .secondary)
                }
                // Real pull/push failures only — shown in alarming red.
                if let err = sync.localizedLastError(localization) {
                    Text(err)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
                // Live-stream health (e.g. a server without SSE, or a
                // transient stream drop) is NOT a sync failure — the loop
                // reconnects with backoff and the safety poll still runs.
                // Shown muted so it doesn't read as "your sync broke".
                if let live = sync.localizedLiveError(localization) {
                    Text(live)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            if pairingShown { PairingAccessSection() }
        }
    }

    /// Pairing is a self-hosted server's, and only once connected to one: the
    /// version, the pair button and Devices & access come from that session.
    private var pairingShown: Bool { sync.connected && sync.sessionMode == .selfHosted }
    /// The buttons, as verbs, while this section is on screen — behind "Use my own server"
    /// in a hosted build, so they are offered only once it is open. The fields are
    /// ConnectSync's arguments, typed into them as a person would.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        func unlessBusy() throws {
            if sync.busy { throw PuppetVerbRefusal(409, "sync is busy; wait for it to settle") }
        }
        guard sync.connected else {
            return [
                PuppetVerbs.Verb(
                    "ConnectSync", optional: ["url", "password"],
                    controls: ["sync.connectAndSync", "sync.serverUrl", "sync.password"]
                ) { arguments in
                    try unlessBusy()
                    if let url = arguments["url"] as? String, !url.isEmpty { sync.serverURL = url }
                    if let typed = arguments["password"] as? String, !typed.isEmpty {
                        password = typed
                    }
                    // The field is seeded from the Keychain, so a stored password is what
                    // the user's own tap would resubmit.
                    guard !password.isEmpty else {
                        throw PuppetVerbRefusal(400, "ConnectSync needs a password; none is stored")
                    }
                    await sync.connectAndSync(notesRoot: store.notesRoot.path, password: password)
                    return ["connected": sync.connected, "status": sync.statusMessage.path]
                }
            ]
        }
        return [
            PuppetVerbs.Verb("SyncNow", controls: ["sync.syncNow"]) { _ in
                try unlessBusy()
                await sync.syncNow()
                return ["status": sync.statusMessage.path]
            },
            PuppetVerbs.Verb("DisconnectSync", controls: ["sync.disconnect"]) { _ in
                try unlessBusy()
                await sync.disconnect()
                return ["connected": sync.connected]
            },
        ]
    }
}
