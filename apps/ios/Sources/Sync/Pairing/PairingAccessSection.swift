import SwiftUI

/// "Your server" rows under the server URL, once connected to a self-hosted
/// server: its version, verbatim, and how to update it.
struct ServerInfoRows: View {
    @EnvironmentObject private var pairing: PairingModel
    @EnvironmentObject private var sync: SyncManager
    @Environment(\.localization) private var localization

    var body: some View {
        LabeledContent(localization.localizedText("sync.serverInfo.version")) {
            Text(version)
                .accessibilityIdentifier("sync-server-version")
        }
        // The version and the Access count, each time this screen opens on a
        // session. On the first row that shows: a list builds rows below the
        // fold only once scrolled to.
        .task { await pairing.refresh(serverURL: sync.serverURL) }
        ServerUpdateLink()
    }

    /// The server's own words; "Unknown" while it has not said or never will.
    private var version: String {
        guard let version = pairing.info?.version, !version.isEmpty else {
            return localization.localizedText("sync.serverInfo.versionUnknown")
        }
        return version
    }
}

/// "How to update your server", opened in the browser. Shown twice when the
/// server is too old to pair; only the Your server row registers the verb.
struct ServerUpdateLink: View {
    var registersVerb = true
    @Environment(\.localization) private var localization
    @Environment(\.openURL) private var openURL

    var body: some View {
        Button {
            open()
        } label: {
            Label(
                localization.localizedText("sync.serverInfo.updateLink"),
                systemImage: "arrow.up.forward.square")
        }
        .puppetVerbs {
            guard registersVerb else { return [] }
            return [
                PuppetVerbs.Verb(
                    "OpenServerUpdateGuide", controls: ["sync.serverInfo.updateLink"]
                ) { open() }
            ]
        }
    }

    private func open() {
        if let url = URL(string: pairingServerUpdateUrl()) { openURL(url) }
    }
}

/// "Access": pair a device or agent, and Devices & access with its count. A
/// server without pairing v1 gets the button disabled and the reason why, with
/// the way to fix it, instead of a prompt that would fail once pasted.
struct PairingAccessSection: View {
    @EnvironmentObject private var pairing: PairingModel
    @EnvironmentObject private var navigation: AppNavigation
    @Environment(\.localization) private var localization

    var body: some View {
        Section(localization.localizedText("sync.pairing.sectionHeading")) {
            if pairing.pairRowShown {
                NavigationLink(value: SyncRoute.pair) {
                    Text(localization.localizedText("sync.pairing.open"))
                        .foregroundStyle(pairing.canPair ? Theme.primary : .secondary)
                }
                .disabled(!pairing.canPair)
                .accessibilityIdentifier("sync-pair-open")
            }
            if !pairing.session.hosted(), pairing.info != nil, !pairing.canPair {
                VStack(alignment: .leading, spacing: 6) {
                    Text(localization.localizedText("sync.serverInfo.tooOldForPairing"))
                        .font(.callout)
                        .accessibilityIdentifier("sync-pairing-too-old")
                    ServerUpdateLink(registersVerb: false)
                        .font(.callout)
                        .buttonStyle(.borderless)
                }
                .listRowBackground(Color.orange.opacity(0.12))
            }
            NavigationLink(value: SyncRoute.access) {
                LabeledContent(localization.localizedText("sync.access.title")) {
                    if let count = pairing.accessCount { Text(count, format: .number) }
                }
            }
            // Read as its label, so the row is OpenDevicesAndAccess; the count is its value.
            .accessibilityLabel(localization.localizedText("sync.access.title"))
            .accessibilityValue(pairing.accessCount.map { "\($0)" } ?? "")
            .accessibilityIdentifier("sync-access-open")
            .puppetVerbs { puppetVerbs }
        }
    }

    /// The two pushes, as their rows' taps.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        [
            PuppetVerbs.Verb("OpenPairing", controls: ["sync.pairing.open"]) { _ in
                guard pairing.canPair else {
                    throw PuppetVerbRefusal(
                        409, "the pair row is disabled: the server can't pair (too old or unknown)")
                }
                navigation.syncPath.append(.pair)
                return [:]
            },
            PuppetVerbs.Verb("OpenDevicesAndAccess", controls: ["sync.access.title"]) {
                navigation.syncPath.append(.access)
            },
        ]
    }
}
