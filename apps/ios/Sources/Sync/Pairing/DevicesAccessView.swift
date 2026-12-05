import SwiftUI

/// "Devices & access": everything that can reach this vault on the server — this
/// person's devices, the agents they paired, and the invites nobody has used
/// yet. Remove is offered only on a row Rust says is `removable`: agents always
/// (their detail screen), devices only on hosted, where removing this device's
/// own row signs it out.
struct DevicesAccessView: View {
    @EnvironmentObject private var pairing: PairingModel
    @EnvironmentObject private var navigation: AppNavigation
    @Environment(\.localization) private var localization
    @State private var confirmingRemoval: AccessSession?

    var body: some View {
        Form {
            switch pairing.access {
            case .idle, .loading:
                Section { ProgressView().frame(maxWidth: .infinity) }
            case .failed:
                Section {
                    Text(localization.localizedText("sync.access.loadFailed"))
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("access-load-failed")
                    Button(localization.localizedText("sync.access.retry")) {
                        Task { await pairing.loadAccess() }
                    }
                }
            case .loaded(let list):
                loaded(list)
            }
            if let error = pairing.actionError {
                Section {
                    Text(localization.localizedText(error))
                        .font(.callout)
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("access-action-error")
                }
            }
        }
        .navigationTitle(localization.localizedText("sync.access.title"))
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await pairing.loadAccess() }
        .task { await pairing.loadAccess() }
        .onDisappear { pairing.actionError = nil }
        .removeAccessConfirmation(session: $confirmingRemoval) { device in
            await pairing.remove(sessionId: device.id)
        }
        .puppetVerbs { puppetVerbs }
    }

    @ViewBuilder
    private func loaded(_ list: AccessList) -> some View {
        let split = PairingText.split(list.sessions)
        Section(localization.localizedText("sync.access.devicesHeading")) {
            ForEach(split.devices, id: \.id) { device in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(PairingText.name(device, localization: localization))
                        Text(
                            device.current
                                ? localization.localizedText("sync.access.thisDevice")
                                : localization.localizedText(
                                    "sync.access.lastUsed",
                                    arguments: [
                                        "time": PairingText.relative(
                                            device.lastUsedAt, localization: localization)
                                    ])
                        )
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                    if device.removable {
                        Spacer()
                        Button(
                            localization.localizedText("sync.access.remove"), role: .destructive
                        ) {
                            confirmingRemoval = device
                        }
                        .buttonStyle(.borderless)
                        .disabled(pairing.busy)
                        .accessibilityIdentifier("device-remove-\(device.id)")
                    }
                }
            }
        }
        Section(localization.localizedText("sync.access.agentsHeading")) {
            if split.agents.isEmpty {
                Text(localization.localizedText("sync.access.noAgents"))
                    .foregroundStyle(.secondary)
            }
            ForEach(split.agents, id: \.id) { agent in
                NavigationLink(value: SyncRoute.agent(agent.id)) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(PairingText.name(agent, localization: localization))
                        Text(
                            localization.localizedText(
                                agent.access == .read
                                    ? "sync.access.agentRead" : "sync.access.agentWrite",
                                arguments: [
                                    "time": PairingText.relative(
                                        agent.lastUsedAt, localization: localization)
                                ])
                        )
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }
                }
            }
        }
        if list.pairing, !list.invites.isEmpty {
            Section(localization.localizedText("sync.access.invitesHeading")) {
                ForEach(list.invites, id: \.id) { invite in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(
                                localization.localizedText(
                                    invite.access == .read
                                        ? "sync.access.inviteRead" : "sync.access.inviteWrite"))
                            Text(
                                localization.localizedText(
                                    "sync.access.inviteExpires",
                                    arguments: [
                                        "minutes": PairingText.minutesLeft(invite.expiresAt)
                                    ])
                            )
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button(
                            localization.localizedText("common.actions.cancel"), role: .destructive
                        ) {
                            Task { await pairing.cancel(inviteId: invite.id) }
                        }
                        .buttonStyle(.borderless)
                        .disabled(pairing.busy)
                    }
                }
            }
        }
    }

    /// An agent row's tap (by the name it shows), an invite's Cancel (by its
    /// place in the list, top first), and Try again.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        switch pairing.access {
        case .failed:
            return [
                PuppetVerbs.Verb("RetryAccessList", controls: ["sync.access.retry"]) {
                    await pairing.loadAccess()
                }
            ]
        case .loaded(let list):
            let agents = PairingText.split(list.sessions).agents
            var verbs: [PuppetVerbs.Verb] = []
            if !agents.isEmpty {
                verbs.append(
                    PuppetVerbs.Verb(
                        "OpenAgent", required: ["name"]
                    ) { arguments in
                        let name = arguments["name"] as? String
                        guard
                            let agent = agents.first(where: {
                                PairingText.name($0, localization: localization) == name
                            })
                        else {
                            let names = agents.map {
                                PairingText.name($0, localization: localization)
                            }
                            throw PuppetVerbRefusal(
                                400, "no agent named \(name ?? ""); agents: \(names)")
                        }
                        navigation.syncPath.append(.agent(agent.id))
                        return [:]
                    })
            }
            if list.sessions.contains(where: { $0.kind == .device && $0.removable }) {
                verbs.append(
                    PuppetVerbs.Verb(
                        "RemoveDevice", required: ["name"], controls: ["sync.access.remove"]
                    ) { arguments in
                        let name = arguments["name"] as? String
                        let removable = list.sessions.filter { $0.kind == .device && $0.removable }
                        let named = removable.filter {
                            PairingText.name($0, localization: localization) == name
                                || $0.id == name
                        }
                        guard named.count == 1 else {
                            let names = removable.map {
                                "\($0.id) (\(PairingText.name($0, localization: localization)))"
                            }
                            throw PuppetVerbRefusal(
                                400, "no one removable device \(name ?? ""); devices: \(names)")
                        }
                        guard await pairing.remove(sessionId: named[0].id) else {
                            throw PuppetVerbRefusal(502, pairing.actionError ?? "remove failed")
                        }
                        return ["remaining": pairing.accessCount ?? 0]
                    })
            }
            if list.pairing, !list.invites.isEmpty {
                verbs.append(
                    PuppetVerbs.Verb(
                        "CancelUnusedInvite", optional: ["index"], integers: ["index"],
                        controls: ["common.actions.cancel"]
                    ) { arguments in
                        let index = (arguments["index"] as? Int) ?? 0
                        guard list.invites.indices.contains(index) else {
                            throw PuppetVerbRefusal(
                                400, "index must be 0..<\(list.invites.count), top first")
                        }
                        guard await pairing.cancel(inviteId: list.invites[index].id) else {
                            throw PuppetVerbRefusal(502, pairing.actionError ?? "cancel failed")
                        }
                        return ["remaining": pairing.accessCount ?? 0]
                    })
            }
            return verbs
        case .idle, .loading:
            return []
        }
    }
}

/// One agent: what it may do, when it connected and from where, when it last
/// synced — and Remove access, after one confirmation.
struct AgentAccessView: View {
    let sessionID: String
    @EnvironmentObject private var pairing: PairingModel
    @EnvironmentObject private var navigation: AppNavigation
    @Environment(\.localization) private var localization
    @State private var confirmingRemoval: AccessSession?

    var body: some View {
        Form {
            if let agent = pairing.session(id: sessionID) {
                Section {
                    LabeledContent(
                        localization.localizedText("sync.pairing.accessLabel"),
                        value: localization.localizedText(PairingText.accessLabel(agent.access)))
                    LabeledContent(
                        localization.localizedText("sync.access.connectedLabel"),
                        value: PairingText.dateTime(agent.createdAt, localization: localization))
                    if let ip = agent.ip {
                        LabeledContent(localization.localizedText("sync.access.fromLabel")) {
                            Text(verbatim: ip)
                        }
                    }
                    LabeledContent(
                        localization.localizedText("sync.access.lastUsedLabel"),
                        value: PairingText.relative(agent.lastUsedAt, localization: localization))
                }
                if agent.removable {
                    Section {
                        Button(role: .destructive) {
                            confirmingRemoval = agent
                        } label: {
                            Text(localization.localizedText("sync.access.remove"))
                        }
                        .disabled(pairing.busy)
                        .accessibilityIdentifier("agent-remove-access")
                    }
                }
                if let error = pairing.actionError {
                    Section {
                        Text(localization.localizedText(error))
                            .font(.callout)
                            .foregroundStyle(.red)
                    }
                }
            }
        }
        .navigationTitle(
            pairing.session(id: sessionID).map {
                PairingText.name($0, localization: localization)
            } ?? ""
        )
        .navigationBarTitleDisplayMode(.inline)
        .removeAccessConfirmation(session: $confirmingRemoval) { agent in
            if await pairing.remove(sessionId: agent.id) { close() }
        }
        .puppetVerbs {
            guard let agent = pairing.session(id: sessionID), agent.removable else { return [] }
            return [
                PuppetVerbs.Verb("RemoveAccess", controls: ["sync.access.remove"]) {
                    confirmingRemoval = agent
                }
            ]
        }
    }

    private func close() {
        if navigation.syncPath.last == .agent(sessionID) { navigation.syncPath.removeLast() }
    }
}
