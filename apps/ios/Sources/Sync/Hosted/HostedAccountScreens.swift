import SwiftUI

/// The region step. Each region is a row; choosing one asks first, because
/// the choice is permanent (ADR 0014, decision 4).
struct RegionStepView: View {
    @ObservedObject var model: HostedSetupModel
    @Environment(\.localization) private var localization

    var body: some View {
        HostedStepHeader(title: "sync.hosted.region.title", explanation: "sync.hosted.region.body")
            .puppetVerbs { puppetVerbs }
        Text(localization.localizedText("sync.hosted.region.permanent"))
            .font(.caption)
            .foregroundStyle(.orange)
        ForEach(model.regions, id: \.id) { region in
            Button {
                model.chooseRegion(region)
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(region.name)
                    if !region.description.isEmpty {
                        Text(region.description)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .disabled(model.busy)
            .accessibilityIdentifier("hosted-region-\(region.id)")
        }
        .confirmationDialog(
            localization.localizedText(
                "sync.hosted.region.confirm.title",
                arguments: ["region": model.proposedRegion?.name ?? ""]),
            isPresented: Binding(
                get: { model.proposedRegion != nil },
                set: { shown in if !shown { model.cancelRegion() } }),
            titleVisibility: .visible
        ) {
            Button(localization.localizedText("sync.hosted.region.confirm.action")) {
                Task { await model.confirmRegion() }
            }
            Button(localization.localizedText("common.actions.cancel"), role: .cancel) {
                model.cancelRegion()
            }
        } message: {
            Text(localization.localizedText("sync.hosted.region.confirm.body"))
        }
    }

    private var puppetVerbs: [PuppetVerbs.Verb] {
        if model.proposedRegion != nil {
            return [
                PuppetVerbs.Verb(
                    "ConfirmDialog", controls: ["sync.hosted.region.confirm.action"]
                ) {
                    await model.confirmRegion()
                },
                PuppetVerbs.Verb("DismissDialog", controls: ["common.actions.cancel"]) {
                    model.cancelRegion()
                },
            ]
        }
        return [
            PuppetVerbs.Verb("ChooseRegion", required: ["regionId"]) { args in
                if model.busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
                let id = args["regionId"] as? String ?? ""
                guard let region = model.regions.first(where: { $0.id == id }) else {
                    let ids = model.regions.map(\.id).joined(separator: ", ")
                    throw PuppetVerbRefusal(404, "no region \"\(id)\"; this server offers: \(ids)")
                }
                model.chooseRegion(region)
                return ["confirming": region.id]
            }
        ]
    }
}

/// An account scheduled for deletion: sync is stopped, and Restore undoes it
/// until `purge_at`. Sign out stays, so a person can leave it to lapse.
struct PendingDeletionView: View {
    @ObservedObject var model: HostedSetupModel
    let onSignOut: () async -> Void
    @Environment(\.localization) private var localization

    var body: some View {
        Text(localization.localizedText("sync.hosted.pendingDeletion.title"))
            .font(.headline)
            .accessibilityIdentifier("hosted-pending-deletion")
            .puppetVerbs { puppetVerbs }
        Text(model.email)
            .font(.callout)
        Text(explanation)
            .font(.caption)
            .foregroundStyle(.secondary)
        Button(localization.localizedText("sync.hosted.pendingDeletion.restore")) {
            Task { await model.restoreAccount() }
        }
        .disabled(model.busy)
        .accessibilityIdentifier("hosted-restore-account")
        Button(localization.localizedText("sync.hosted.account.signOut"), role: .destructive) {
            Task { await onSignOut() }
        }
        .disabled(model.busy)
    }

    private var explanation: String {
        if let purgeAt = model.purgeAt, let millis = timestampMillis(purgeAt) {
            return localization.localizedText(
                "sync.hosted.pendingDeletion.body",
                arguments: ["date": localization.localizedAbsoluteDate(millis)])
        }
        return localization.localizedText("sync.hosted.pendingDeletion.bodyNoDate")
    }

    private var puppetVerbs: [PuppetVerbs.Verb] {
        func unlessBusy() throws {
            if model.busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
        }
        return [
            PuppetVerbs.Verb(
                "RestoreAccount", controls: ["sync.hosted.pendingDeletion.restore"]
            ) {
                try unlessBusy()
                await model.restoreAccount()
            },
            PuppetVerbs.Verb("SignOutOfFuto", controls: ["sync.hosted.account.signOut"]) {
                try unlessBusy()
                await onSignOut()
            },
        ]
    }
}

/// Every device signed in to this account. Signing this device out here is
/// the same as Sign out (ADR 0014, decision 10).
struct DevicesView: View {
    @ObservedObject var model: HostedSetupModel
    @Environment(\.localization) private var localization

    var body: some View {
        HostedStepHeader(
            title: "sync.hosted.devices.title", explanation: "sync.hosted.devices.body"
        )
        .puppetVerbs { puppetVerbs }
        ForEach(model.devices, id: \.id) { device in
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(device.deviceName ?? device.userAgent)
                    if device.current {
                        Text(localization.localizedText("sync.hosted.devices.thisDevice"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else if let millis = timestampMillis(device.lastUsedAt) {
                        Text(
                            localization.localizedText(
                                "sync.hosted.devices.lastUsed",
                                arguments: ["when": localization.localizedRelativeTime(millis)])
                        )
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }
                }
                Spacer()
                Button(
                    localization.localizedText("sync.hosted.devices.revoke.action"),
                    role: .destructive
                ) {
                    Task { await model.revokeDevice(device.id) }
                }
                .buttonStyle(.borderless)
                .disabled(model.busy)
            }
            .accessibilityIdentifier("hosted-device-\(device.id)")
        }
        Button(localization.localizedText("sync.hosted.devices.done")) {
            Task { await model.backToAccount() }
        }
        .disabled(model.busy)
    }

    private var puppetVerbs: [PuppetVerbs.Verb] {
        [
            PuppetVerbs.Verb(
                "RevokeDevice", required: ["device"],
                controls: ["sync.hosted.devices.revoke.action"]
            ) { args in
                if model.busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
                // A session id, or a device name when exactly one device has it.
                let wanted = args["device"] as? String ?? ""
                let named = model.devices.filter { $0.deviceName == wanted }
                let match =
                    model.devices.first { $0.id == wanted } ?? (named.count == 1 ? named[0] : nil)
                guard let id = match?.id else {
                    let ids = model.devices.map {
                        "\($0.id) (\($0.deviceName ?? $0.userAgent)\($0.current ? ", this device" : ""))"
                    }
                    throw PuppetVerbRefusal(
                        404,
                        "no one device \"\(wanted)\"; signed in: \(ids.joined(separator: "; "))")
                }
                await model.revokeDevice(id)
                return ["screen": "\(model.screen)", "devices": model.devices.map(\.id)]
            },
            PuppetVerbs.Verb("CloseDevices", controls: ["sync.hosted.devices.done"]) {
                await model.backToAccount()
            },
        ]
    }
}
