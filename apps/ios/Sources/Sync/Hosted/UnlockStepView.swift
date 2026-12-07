import SwiftUI

/// The two doors into an existing vault, on one screen so a person picks
/// whichever they can do right now (parent spec user story 19): show a code
/// for an unlocked device to scan, or type the recovery key.
///
/// A vault an earlier test version set up may have no recovery key
/// (`hasRecoveryKey` false). Then only the scan door is offered, with a line
/// saying why.
///
/// The door is chosen through a callback rather than a binding because leaving
/// the scan door has to stop a live pairing wait, which only the model can do.
struct UnlockStepView: View {
    let door: UnlockDoor
    let hasRecoveryKey: Bool
    let busy: Bool
    let pairing: PairingState
    let pairingPayload: String?
    let pairingExpiresAt: String?
    let onChooseDoor: (UnlockDoor) -> Void
    let onRecoveryKey: (String) async -> Void
    let onShowPairingCode: () async -> Void
    let onCancelPairing: () -> Void

    @Environment(\.localization) private var localization
    @State private var typedRecoveryKey = ""

    private var doors: [UnlockDoor] { hasRecoveryKey ? UnlockDoor.allCases : [.scan] }

    var body: some View {
        HostedStepHeader(
            title: "sync.hosted.unlock.title",
            explanation: "sync.hosted.unlock.body"
        )
        // The step's verbs, on its one row that is always there.
        .puppetVerbs { puppetVerbs }

        if hasRecoveryKey {
            ForEach(doors) { option in
                Button {
                    onChooseDoor(option)
                } label: {
                    HStack {
                        Text(
                            localization.localizedText(
                                "sync.hosted.unlock.doors.\(option.rawValue)")
                        )
                        .foregroundStyle(.primary)
                        Spacer()
                        if door == option {
                            Image(systemName: "checkmark").foregroundStyle(Theme.primary)
                        }
                    }
                }
                .accessibilityIdentifier("hosted-door-\(option.rawValue)")
                .accessibilityAddTraits(door == option ? [.isSelected] : [])
            }
        } else {
            Text(localization.localizedText("sync.hosted.unlock.noRecoveryKey"))
                .font(.callout)
                .accessibilityIdentifier("hosted-unlock-no-recovery-key")
        }

        switch door {
        case .scan:
            ShowPairingCodeView(
                pairing: pairing,
                payload: pairingPayload,
                expiresAt: pairingExpiresAt,
                busy: busy,
                onShow: onShowPairingCode,
                onCancel: onCancelPairing
            )
        case .recoveryKey:
            TextField(
                localization.localizedText("sync.hosted.unlock.recoveryKeyPlaceholder"),
                text: $typedRecoveryKey
            )
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .accessibilityLabel(localization.localizedText("sync.hosted.unlock.recoveryKeyLabel"))
            .accessibilityIdentifier("hosted-unlock-recovery-key")
            .onSubmit(submit)
            Text(localization.localizedText("sync.hosted.unlock.recoveryKeyHint"))
                .font(.caption2)
                .foregroundStyle(.secondary)
            Button(
                busy
                    ? localization.localizedText("sync.working")
                    : localization.localizedText("sync.hosted.unlock.button"),
                action: submit
            )
            .disabled(busy || typedRecoveryKey.isEmpty)
            .accessibilityIdentifier("hosted-unlock")
        }
    }

    private func submit() {
        if busy || door != .recoveryKey || typedRecoveryKey.isEmpty { return }
        Task { await onRecoveryKey(typedRecoveryKey) }
    }

    /// What the agent calls each door: `scan` is THIS device showing a code for
    /// another to scan, which a name with "scan" in it would read backwards.
    private static let methods: [UnlockDoor: String] = [
        .recoveryKey: "recoveryKey", .scan: "anotherDevice",
    ]

    /// The recovery key is the Unlock button's one argument, typed in as a
    /// person would. The scan door's own controls are ShowPairingCodeView's.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        var verbs: [PuppetVerbs.Verb] = []
        if hasRecoveryKey {
            verbs.append(
                PuppetVerbs.Verb("SelectUnlockMethod", required: ["method"]) { arguments in
                    let method = arguments["method"] as? String
                    guard let chosen = Self.methods.first(where: { $0.value == method })?.key
                    else {
                        throw PuppetVerbRefusal(400, "method is recoveryKey or anotherDevice")
                    }
                    onChooseDoor(chosen)
                    return [:]
                })
        }
        if door == .recoveryKey {
            verbs.append(
                PuppetVerbs.Verb(
                    "UnlockVault", required: ["recoveryKey"],
                    controls: [
                        "sync.hosted.unlock.recoveryKeyLabel", "sync.hosted.unlock.button",
                        "sync.working",
                    ]
                ) { arguments in
                    if busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
                    let typed = (arguments["recoveryKey"] as? String) ?? ""
                    typedRecoveryKey = typed
                    await onRecoveryKey(typed)
                    return [:]
                })
        }
        return verbs
    }
}
