import SwiftUI

/// The region step. Each region is a row; tapping one chooses it, for good
/// (ADR 0014, decision 4), which the step's caption says.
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
                Task { await model.chooseRegion(region) }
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
    }

    private var puppetVerbs: [PuppetVerbs.Verb] {
        [
            PuppetVerbs.Verb("ChooseRegion", required: ["regionId"]) { args in
                if model.busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
                let id = args["regionId"] as? String ?? ""
                guard let region = model.regions.first(where: { $0.id == id }) else {
                    let ids = model.regions.map(\.id).joined(separator: ", ")
                    throw PuppetVerbRefusal(404, "no region \"\(id)\"; this server offers: \(ids)")
                }
                await model.chooseRegion(region)
                return ["chose": region.id]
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
