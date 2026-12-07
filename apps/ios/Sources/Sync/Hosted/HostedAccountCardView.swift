import SwiftUI

/// What a signed-in device shows: who is signed in, where the notes are
/// stored, the subscription in words, the payment provider's portal where this
/// build may link to it, Delete account, and Sign out.
///
/// The app writes no billing state — cancellation, invoices, and cards live
/// behind the portal (ADR 0003, decision 8).
struct HostedAccountCardView: View {
    let email: String
    let regionName: String?
    let billing: BillingStatus?
    /// Said instead of a portal button when this build may not link to it.
    let manageLine: String?
    /// What this vault's sync session is doing, in words the sync screen
    /// already uses. Shown here because the end of the wizard is a running
    /// sync: a card that reported only the account would leave a person
    /// watching `0 B of 10 GB used` with no sign anything had started.
    let syncStatus: String
    let busy: Bool
    /// Nil where the portal may not be linked to (ADR 0005, 0014).
    let onManage: (() async -> Void)?
    /// The FUTO account's own page, in the auth sheet.
    let onManageAccount: () -> Void
    let onNewRecoveryKey: () async -> Void
    /// Opens the scanner, which the Sync screen pushes (see ScanAnotherDeviceView).
    let onScan: () -> Void
    let onDeleteAccount: () async -> Void
    let onSignOut: () async -> Void

    @Environment(\.localization) private var localization
    @State private var confirmingSignOut = false
    @State private var confirmingDelete = false
    @State private var confirmingNewKey = false

    var body: some View {
        Text(localization.localizedText("sync.hosted.account.heading"))
            .font(.headline)
            // The card's verbs, on its one row that is always there.
            .puppetVerbs { puppetVerbs }

        Text(email)
            .font(.callout)
            .textSelection(.enabled)
            .accessibilityIdentifier("hosted-account-email")

        if let regionName {
            Text(
                localization.localizedText(
                    "sync.hosted.account.region", arguments: ["region": regionName])
            )
            .font(.caption)
            .foregroundStyle(.secondary)
            .accessibilityIdentifier("hosted-account-region")
        }

        if let billing {
            let state = subscriptionStateMessage(billing, localization)
            Text(localization.localizedText(state.path, arguments: state.arguments))
                .font(.callout)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("hosted-account-state")
            // Where it was bought, which is also where it is managed.
            if let source = subscriptionSourceMessage(billing.source) {
                Text(localization.localizedText(source.path, arguments: source.arguments))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("hosted-account-source")
            }
        }

        Text(syncStatus)
            .font(.caption)
            .foregroundStyle(.secondary)
            .accessibilityIdentifier("hosted-account-sync-status")

        if let onManage {
            Button(localization.localizedText("sync.hosted.account.manageSubscription")) {
                Task { await onManage() }
            }
            .disabled(busy)
            .accessibilityIdentifier("hosted-manage-subscription")
        } else if let manageLine {
            Text(manageLine)
                .font(.caption)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
        }

        Button(
            localization.localizedText("sync.hosted.account.manageAccount"),
            action: onManageAccount
        )
        .disabled(busy)
        .accessibilityIdentifier("hosted-manage-account")

        // A new key, never the old one shown again: Rust forgot it once it was
        // confirmed saved. This device holds the vault key, so nothing is asked,
        // but the old key stops working at once, so it asks first.
        Button(localization.localizedText("sync.hosted.account.newRecoveryKey")) {
            confirmingNewKey = true
        }
        .disabled(busy)
        .accessibilityIdentifier("hosted-new-recovery-key")
        .confirmationDialog(
            localization.localizedText("sync.hosted.account.newRecoveryKeyConfirmation.title"),
            isPresented: $confirmingNewKey,
            titleVisibility: .visible
        ) {
            Button(
                localization.localizedText(
                    "sync.hosted.account.newRecoveryKeyConfirmation.confirmAction"),
                role: .destructive
            ) {
                Task { await onNewRecoveryKey() }
            }
            Button(localization.localizedText("common.actions.cancel"), role: .cancel) {}
        } message: {
            Text(
                localization.localizedText(
                    "sync.hosted.account.newRecoveryKeyConfirmation.body"))
        }

        // This device holds the vault key, so it is the one that can hand it to
        // a new device: phones scan, laptops show (ADR 0003, decision 5).
        Button(action: onScan) {
            Label(
                localization.localizedText("sync.hosted.pairing.scan.action"),
                systemImage: "qrcode.viewfinder")
        }
        .accessibilityIdentifier("hosted-scan-another-device")

        Button(role: .destructive) {
            confirmingSignOut = true
        } label: {
            Text(localization.localizedText("sync.hosted.account.signOut"))
        }
        .disabled(busy)
        .accessibilityIdentifier("hosted-sign-out")
        .confirmationDialog(
            localization.localizedText("sync.hosted.signOut.confirmationTitle"),
            isPresented: $confirmingSignOut,
            titleVisibility: .visible
        ) {
            Button(localization.localizedText("sync.hosted.account.signOut"), role: .destructive) {
                Task { await onSignOut() }
            }
            Button(localization.localizedText("common.actions.cancel"), role: .cancel) {}
        } message: {
            Text(localization.localizedText("sync.hosted.signOut.ios.confirmationBody"))
        }

        Button(role: .destructive) {
            confirmingDelete = true
        } label: {
            Text(localization.localizedText("sync.hosted.account.delete.button"))
        }
        .disabled(busy)
        .accessibilityIdentifier("hosted-delete-account")
        .confirmationDialog(
            localization.localizedText("sync.hosted.account.delete.confirmationTitle"),
            isPresented: $confirmingDelete,
            titleVisibility: .visible
        ) {
            Button(
                localization.localizedText("sync.hosted.account.delete.confirmAction"),
                role: .destructive
            ) {
                Task { await onDeleteAccount() }
            }
            Button(localization.localizedText("common.actions.cancel"), role: .cancel) {}
        } message: {
            Text(localization.localizedText("sync.hosted.account.delete.confirmationBody"))
        }
    }
    /// The card's buttons. Sign out asks first: the confirmation's own ConfirmDialog or
    /// DismissDialog answers it.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        func unlessBusy() throws {
            if busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
        }
        if confirmingNewKey {
            return [
                PuppetVerbs.Verb(
                    "ConfirmDialog",
                    controls: ["sync.hosted.account.newRecoveryKeyConfirmation.confirmAction"]
                ) {
                    confirmingNewKey = false
                    await onNewRecoveryKey()
                },
                PuppetVerbs.Verb("DismissDialog", controls: ["common.actions.cancel"]) {
                    confirmingNewKey = false
                },
            ]
        }
        if confirmingDelete {
            return [
                PuppetVerbs.Verb(
                    "ConfirmDialog", controls: ["sync.hosted.account.delete.confirmAction"]
                ) {
                    confirmingDelete = false
                    await onDeleteAccount()
                },
                PuppetVerbs.Verb("DismissDialog", controls: ["common.actions.cancel"]) {
                    confirmingDelete = false
                },
            ]
        }
        if confirmingSignOut {
            return [
                PuppetVerbs.Verb("ConfirmDialog", controls: ["sync.hosted.account.signOut"]) {
                    confirmingSignOut = false
                    await onSignOut()
                },
                PuppetVerbs.Verb("DismissDialog", controls: ["common.actions.cancel"]) {
                    confirmingSignOut = false
                },
            ]
        }
        var verbs: [PuppetVerbs.Verb] = []
        if let onManage {
            verbs.append(
                PuppetVerbs.Verb(
                    "ManageSubscription", controls: ["sync.hosted.account.manageSubscription"]
                ) {
                    try unlessBusy()
                    await onManage()
                })
        }
        return verbs + [
            PuppetVerbs.Verb("ManageFutoAccount", controls: ["sync.hosted.account.manageAccount"]) {
                try unlessBusy()
                onManageAccount()
            },
            PuppetVerbs.Verb(
                "ReplaceRecoveryKey", controls: ["sync.hosted.account.newRecoveryKey"]
            ) {
                try unlessBusy()
                confirmingNewKey = true
            },
            PuppetVerbs.Verb("OpenScanner", controls: ["sync.hosted.pairing.scan.action"]) {
                onScan()
            },
            PuppetVerbs.Verb(
                "DeleteAccount", controls: ["sync.hosted.account.delete.button"]
            ) {
                try unlessBusy()
                confirmingDelete = true
            },
            PuppetVerbs.Verb(
                "SignOutOfFuto", optional: ["answer"], controls: ["sync.hosted.account.signOut"]
            ) { _ in
                try unlessBusy()
                confirmingSignOut = true
                return [:]
            },
        ]
    }
}
