import SwiftUI
import UIKit

/// "Pair a device or agent", pushed onto the Sync sheet: choose what the agent
/// may do, create the invite, and hand over the prompt. Creating it IS the
/// approval — there is no second tap — so this screen only shows the invite
/// until it is used, cancelled or expires. Leaving it stops the watching and
/// nothing else: the invite stays live and is listed under Devices & access.
struct PairAgentView: View {
    @EnvironmentObject private var pairing: PairingModel
    @EnvironmentObject private var navigation: AppNavigation
    @Environment(\.localization) private var localization
    @StateObject private var flow: InviteFlow
    /// "Copied" replaces "Copy prompt" for two seconds after a copy.
    @State private var copiedAt: Date?
    @State private var confirmingRemoval: AccessSession?

    init(session: PairingSession) {
        _flow = StateObject(wrappedValue: InviteFlow(session: session))
    }

    var body: some View {
        content
            .navigationTitle(localization.localizedText(title))
            .navigationBarTitleDisplayMode(.inline)
            .puppetVerbs { puppetVerbs }
            .task(id: flow.waitingID) { await flow.watch() }
            .onChange(of: flow.waitingID) {
                // Used or expired: the list behind this screen changed.
                Task { await pairing.loadAccess() }
            }
            .onChange(of: isCancelled) { _, cancelled in
                if cancelled { close() }
            }
            .removeAccessConfirmation(session: $confirmingRemoval) { session in
                if await pairing.remove(sessionId: session.id) { close() }
            }
    }

    private var title: String {
        switch flow.phase {
        case .waiting: "sync.pairing.readyTitle"
        case .connected: "sync.pairing.usedTitle"
        case .expired: "sync.pairing.expiredScreenTitle"
        case .choosing, .creating, .cancelled: "sync.pairing.title"
        }
    }

    private var isCancelled: Bool {
        if case .cancelled = flow.phase { return true }
        return false
    }

    @ViewBuilder
    private var content: some View {
        switch flow.phase {
        case .choosing, .creating, .cancelled:
            chooser
        case .waiting(let invite):
            waiting(invite)
        case .connected(let invite, let session):
            connected(invite, session)
        case .expired:
            expired
        }
    }

    // MARK: Choose access

    private var creating: Bool {
        if case .creating = flow.phase { return true }
        return false
    }

    private var chooser: some View {
        Form {
            Section {
                Text(localization.localizedText("sync.pairing.intro"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Section(localization.localizedText("sync.pairing.accessHeading")) {
                Button {
                    flow.access = .read
                } label: {
                    accessOption(
                        .read, title: Text(localization.localizedText("sync.pairing.accessRead")),
                        detail: Text(localization.localizedText("sync.pairing.accessReadDetail")))
                }
                .buttonStyle(.plain)
                .disabled(creating)
                .accessibilityAddTraits(flow.access == .read ? .isSelected : [])
                Button {
                    flow.access = .write
                } label: {
                    accessOption(
                        .write, title: Text(localization.localizedText("sync.pairing.accessWrite")),
                        detail: Text(localization.localizedText("sync.pairing.accessWriteDetail")))
                }
                .buttonStyle(.plain)
                .disabled(creating)
                .accessibilityAddTraits(flow.access == .write ? .isSelected : [])
            }
            Section {
                Button {
                    Task { await flow.create() }
                } label: {
                    HStack {
                        Spacer()
                        if creating {
                            ProgressView().tint(.white).padding(.trailing, 4)
                        }
                        Text(
                            localization.localizedText(
                                creating ? "sync.pairing.creating" : "sync.pairing.createInvite")
                        )
                        .bold()
                        Spacer()
                    }
                    .foregroundStyle(.white)
                }
                .disabled(creating)
                .listRowBackground(Theme.primary.opacity(creating ? 0.6 : 1))
                .accessibilityIdentifier("pair-create-invite")
            } footer: {
                VStack(alignment: .leading, spacing: 6) {
                    if let error = flow.error {
                        Text(localization.localizedText(error))
                            .foregroundStyle(.red)
                            .accessibilityIdentifier("pair-error")
                    }
                    Text(
                        localization.localizedText(
                            "sync.pairing.finePrint",
                            arguments: ["minutes": Int(pairingInviteMinutes())]))
                }
            }
        }
    }

    /// One access choice: a radio mark, what it allows, and what it can't.
    private func accessOption(_ access: PairingAccess, title: Text, detail: Text) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: flow.access == access ? "largecircle.fill.circle" : "circle")
                .foregroundStyle(flow.access == access ? Theme.primary : .secondary)
                .imageScale(.large)
            VStack(alignment: .leading, spacing: 2) {
                title.foregroundStyle(.primary)
                detail
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    // MARK: The invite

    private func waiting(_ invite: Invite) -> some View {
        let prompt = PairingText.prompt(for: invite, localization: localization)
        return ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(localization.localizedText("sync.pairing.pasteHint"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Text(prompt)
                    .font(.footnote.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .background(
                        Color(uiColor: .secondarySystemGroupedBackground),
                        in: RoundedRectangle(cornerRadius: 10)
                    )
                    .accessibilityIdentifier("pair-prompt")
                Button {
                    copy(prompt)
                } label: {
                    Text(
                        localization.localizedText(
                            copiedAt == nil ? "sync.pairing.copyPrompt" : "sync.pairing.copied")
                    )
                    .bold()
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .accessibilityIdentifier("pair-copy-prompt")
                HStack(spacing: 8) {
                    ProgressView().accessibilityHidden(true)
                    TimelineView(.periodic(from: .now, by: 1)) { context in
                        Text(
                            localization.localizedText(
                                "sync.pairing.waiting",
                                arguments: [
                                    "remaining": formatPairingCountdown(
                                        pairingSecondsRemaining(
                                            until: invite.expiresAt, now: context.date))
                                ])
                        )
                        .monospacedDigit()
                    }
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("pair-waiting")
                }
                .frame(maxWidth: .infinity)
                Button(role: .destructive) {
                    Task { await flow.cancel() }
                } label: {
                    Text(localization.localizedText("sync.pairing.cancelInvite"))
                        .frame(maxWidth: .infinity)
                }
                .accessibilityIdentifier("pair-cancel-invite")
                if let error = flow.error {
                    Text(localization.localizedText(error))
                        .font(.callout)
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("pair-error")
                }
            }
            .padding()
        }
        .background(Color(uiColor: .systemGroupedBackground))
    }

    private func copy(_ prompt: String) {
        UIPasteboard.general.string = prompt
        PuppetVerbs.shared.recordCopy(prompt)
        let now = Date()
        copiedAt = now
        Task {
            try? await Task.sleep(for: .seconds(2))
            if copiedAt == now { copiedAt = nil }
        }
    }

    // MARK: Used

    private func connected(_ invite: Invite, _ session: AccessSession?) -> some View {
        let name =
            session.map { PairingText.name($0, localization: localization) }
            ?? localization.localizedText("sync.access.unnamedDevice")
        return ScrollView {
            VStack(spacing: 20) {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 56))
                    .foregroundStyle(.green)
                    .padding(.top, 24)
                Text(
                    localization.localizedText(
                        "sync.pairing.connectedTitle", arguments: ["deviceName": name])
                )
                .font(.title3.bold())
                .multilineTextAlignment(.center)
                .accessibilityIdentifier("pair-connected-title")
                VStack(alignment: .leading, spacing: 12) {
                    detailRow(
                        "sync.pairing.accessLabel",
                        localization.localizedText(
                            PairingText.accessLabel(invite.access == .read ? .read : .write)))
                    if let session {
                        Divider()
                        VStack(alignment: .leading, spacing: 4) {
                            HStack {
                                Text(localization.localizedText("sync.pairing.connectedLabel"))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                Spacer()
                                Text(localization.localizedText("sync.pairing.serverSaw"))
                                    .font(.caption2)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(.green.opacity(0.15), in: Capsule())
                                    .foregroundStyle(.green)
                            }
                            Text(
                                localization.localizedText(
                                    "sync.pairing.connectedValue",
                                    arguments: [
                                        "time": PairingText.dateTime(
                                            session.createdAt, localization: localization),
                                        "ipAddress": session.ip ?? "",
                                    ]))
                        }
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    Color(uiColor: .secondarySystemGroupedBackground),
                    in: RoundedRectangle(cornerRadius: 10))
                Text(localization.localizedText("sync.pairing.notExpected"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Button {
                    close()
                } label: {
                    Text(localization.localizedText("common.actions.done"))
                        .bold()
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                if let session {
                    Button(role: .destructive) {
                        confirmingRemoval = session
                    } label: {
                        Text(localization.localizedText("sync.access.remove"))
                    }
                    .accessibilityIdentifier("pair-remove-access")
                }
            }
            .padding()
        }
        .background(Color(uiColor: .systemGroupedBackground))
    }

    private func detailRow(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(localization.localizedText(label))
                .font(.caption)
                .foregroundStyle(.secondary)
            Text(value)
        }
    }

    // MARK: Expired

    private var expired: some View {
        VStack(spacing: 16) {
            Image(systemName: "clock.badge.xmark")
                .font(.system(size: 48))
                .foregroundStyle(.secondary)
                .padding(.top, 32)
            Text(localization.localizedText("sync.pairing.expiredTitle"))
                .font(.title3.bold())
                .accessibilityIdentifier("pair-expired-title")
            Text(localization.localizedText("sync.pairing.expiredBody"))
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            Button {
                flow.startOver()
            } label: {
                Text(localization.localizedText("sync.pairing.newInvite"))
                    .bold()
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            Spacer()
        }
        .padding()
        .frame(maxWidth: .infinity)
        .background(Color(uiColor: .systemGroupedBackground))
    }

    /// Back to the Sync screen, as Back does.
    private func close() {
        if navigation.syncPath.last == .pair { navigation.syncPath.removeLast() }
    }

    // MARK: Puppet

    /// This screen's controls, per phase. Done is the sheet's `GoBack`.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        switch flow.phase {
        case .choosing:
            return [
                PuppetVerbs.Verb(
                    "ChoosePairingAccess", required: ["access"],
                    controls: [
                        "sync.pairing.accessRead", "sync.pairing.accessReadDetail",
                        "sync.pairing.accessWrite", "sync.pairing.accessWriteDetail",
                    ]
                ) { arguments in
                    switch arguments["access"] as? String {
                    case "read": flow.access = .read
                    case "write": flow.access = .write
                    default: throw PuppetVerbRefusal(400, "access must be read or write")
                    }
                    return ["access": arguments["access"] ?? ""]
                },
                PuppetVerbs.Verb("CreateInvite", controls: ["sync.pairing.createInvite"]) { _ in
                    await flow.create()
                    if let error = flow.error { throw PuppetVerbRefusal(502, error) }
                    return ["expiresAt": flow.invite?.expiresAt ?? ""]
                },
            ]
        case .waiting(let invite):
            return [
                PuppetVerbs.Verb(
                    "CopyPrompt", controls: ["sync.pairing.copyPrompt", "sync.pairing.copied"]
                ) {
                    copy(PairingText.prompt(for: invite, localization: localization))
                },
                PuppetVerbs.Verb("CancelInvite", controls: ["sync.pairing.cancelInvite"]) {
                    await flow.cancel()
                    if let error = flow.error { throw PuppetVerbRefusal(502, error) }
                },
            ]
        case .connected(_, let session?):
            return [
                PuppetVerbs.Verb("RemoveAccess", controls: ["sync.access.remove"]) {
                    confirmingRemoval = session
                }
            ]
        case .expired:
            return [
                PuppetVerbs.Verb("NewInvite", controls: ["sync.pairing.newInvite"]) {
                    flow.startOver()
                }
            ]
        case .creating, .connected, .cancelled:
            return []
        }
    }
}

extension View {
    /// "Remove dots agent on jfedora?" — the one confirmation before an agent's
    /// session is ended, with the puppet's ConfirmDialog and DismissDialog while
    /// it is up.
    func removeAccessConfirmation(
        session: Binding<AccessSession?>,
        onConfirm: @escaping (AccessSession) async -> Void
    ) -> some View {
        modifier(RemoveAccessConfirmation(session: session, onConfirm: onConfirm))
    }
}

private struct RemoveAccessConfirmation: ViewModifier {
    @Binding var session: AccessSession?
    let onConfirm: (AccessSession) async -> Void
    @Environment(\.localization) private var localization

    func body(content: Content) -> some View {
        content
            .alert(
                localization.localizedText(
                    "sync.access.removeTitle",
                    arguments: [
                        "deviceName": session.map {
                            PairingText.name($0, localization: localization)
                        } ?? ""
                    ]),
                isPresented: Binding(
                    get: { session != nil }, set: { if !$0 { session = nil } }),
                presenting: session
            ) { target in
                Button(localization.localizedText("common.actions.cancel"), role: .cancel) {}
                Button(localization.localizedText("sync.access.removeConfirm"), role: .destructive)
                {
                    Task { await onConfirm(target) }
                }
            } message: { target in
                Text(
                    localization.localizedText(
                        target.current
                            ? "sync.hosted.devices.revokeThis.confirmationBody"
                            : "sync.access.removeBody"))
            }
            .background {
                if let target = session {
                    Color.clear.puppetVerbs(modal: true) {
                        [
                            PuppetVerbs.Verb(
                                "ConfirmDialog", controls: ["sync.access.removeConfirm"]
                            ) {
                                session = nil
                                await onConfirm(target)
                            },
                            PuppetVerbs.Verb("DismissDialog", controls: ["common.actions.cancel"]) {
                                session = nil
                            },
                        ]
                    }
                }
            }
    }
}
