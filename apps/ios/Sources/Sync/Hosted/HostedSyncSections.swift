import SwiftUI

/// The hosted sync surface on the Sync sheet: the wizard, the account card, the
/// two refused-write banners, the "Use my own server" disclosure, and the
/// scanner the account card opens. It owns the sheet's `Form`, because a screen
/// pushed from code has to be declared outside the Form's rows.
///
/// Which screen this shows comes from Rust's `currentStep` every time it loads.
/// Nothing here remembers a position, which is what makes quitting halfway
/// through setup and reopening land on the right step (ADR 0003, decision 3).
struct HostedSyncSections: View {
    @StateObject private var model: HostedSetupModel
    /// The one session this app runs. The account card reports its status,
    /// because after the wizard finishes what a person is waiting on is a sync,
    /// not a screen — and it carries the one fact the wizard cannot learn on its
    /// own: whether the last completed cycle's writes were refused.
    @ObservedObject private var sync: SyncManager
    /// Where this app is sold from decides how the subscribe step may sell;
    /// Rust's rule reads it, this only passes it on.
    @EnvironmentObject private var storefront: LicenseStorefront
    @Environment(\.localization) private var localization
    @State private var confirmingForget = false

    init(notesRoot: String, store: NotesStore, sync: SyncManager) {
        _model = StateObject(
            wrappedValue: HostedSetupModel.live(notesRoot: notesRoot, store: store, sync: sync)
        )
        _sync = ObservedObject(wrappedValue: sync)
    }

    var body: some View {
        Form {
            if let error = model.errorMessage {
                Section {
                    Text(localization.localizedText(error.path, arguments: error.arguments))
                        .font(.callout)
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("hosted-error")
                }
            }

            bannerSection

            Section { stepContent }

            if model.checkingOut {
                Section {
                    HStack {
                        ProgressView()
                        Text(localization.localizedText("sync.hosted.subscribe.waiting"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Button(localization.localizedText("sync.hosted.cancel")) {
                        model.cancelWaiting()
                    }
                }
            }

            // Self-hosting is unchanged and stays available. The disclosed
            // panel is literally the sections a flag-off build renders, not a
            // copy of them (parent spec user story 34). The offer goes away
            // once hosted sync is set up.
            if model.settingUp {
                Section {
                    Button {
                        model.selfHostedOpen.toggle()
                    } label: {
                        Label(
                            localization.localizedText("sync.hosted.useMyOwnServer"),
                            systemImage: model.selfHostedOpen ? "chevron.down" : "chevron.right"
                        )
                    }
                    .accessibilityIdentifier("hosted-use-my-own-server")
                }
                if model.selfHostedOpen {
                    SelfHostedSyncSections()
                }
            }

            NotesFolderSection()
        }
        // The scanner is open while the model says so, as Android's dialog is: the
        // account card opens it, Back closes it, and signing out takes it down.
        .navigationDestination(
            isPresented: Binding(
                get: { model.scanPhase != .closed },
                set: { open in if !open { model.closeScanner() } })
        ) {
            ScanAnotherDeviceView(model: model)
        }
        .puppetVerbs { puppetVerbs }
        .task { await model.load() }
        // The refused cycle may have ended long before this screen opened, and
        // may end again while it is open; both must reach the banner.
        .onAppear { model.writeRefusal = sync.lastWriteRefusal }
        .onReceive(sync.$lastWriteRefusal) { model.writeRefusal = $0 }
        .onAppear { model.storefrontCountry = storefront.country }
        .onReceive(storefront.$country) { model.storefrontCountry = $0 }
        // A renewal or a purchase approved elsewhere reached the server from
        // the launch listener: read the account again.
        .onReceive(NotificationCenter.default.publisher(for: .hostedBillingChanged)) { _ in
            Task { await model.checkSubscription() }
        }
    }

    /// The section's own controls; each step's are verbs in its view. The banners'
    /// buttons are labelled by their caller, so the verbs claim the step buttons'.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        var verbs: [PuppetVerbs.Verb] = []
        func unlessBusy() throws {
            if model.busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
        }
        if confirmingForget {
            return [
                PuppetVerbs.Verb(
                    "ConfirmDialog", controls: ["sync.hosted.signIn.forgetVault.confirmAction"]
                ) {
                    confirmingForget = false
                    await model.forgetVault()
                },
                PuppetVerbs.Verb("DismissDialog", controls: ["common.actions.cancel"]) {
                    confirmingForget = false
                },
            ]
        }
        if model.screen == .signIn && model.holdsVault && !model.signingIn {
            verbs.append(
                PuppetVerbs.Verb(
                    "ForgetVault", optional: ["answer"],
                    controls: ["sync.hosted.signIn.forgetVault.button"]
                ) { _ in
                    try unlessBusy()
                    confirmingForget = true
                    return [:]
                })
        }
        if model.screen == .signIn && !model.signingIn {
            verbs.append(
                PuppetVerbs.Verb("StartSignIn", controls: ["sync.hosted.signIn.button"]) { _ in
                    try unlessBusy()
                    return await PuppetVerbs.begin { await model.signIn() }
                })
        }
        #if DEBUG
            // The auth sheet is OS UI Puppet cannot reach, so a debug build
            // finishes a sign-in — a re-authentication too — as a test user of
            // the hosted test stack's mock identity provider.
            if model.screen == .signIn || model.signingIn {
                verbs.append(
                    PuppetVerbs.Verb("DebugSignIn", required: ["sub"]) { args in
                        let sub = args["sub"] as? String ?? ""
                        if sub.isEmpty { throw PuppetVerbRefusal(400, "sub is required") }
                        await model.debugSignIn(sub: sub)
                        return ["screen": "\(model.screen)"]
                    })
            }
        #endif
        if model.purchaseSurface?.webCheckout == true
            && (model.screen == .subscribe || model.banner == .syncPaused)
        {
            verbs.append(
                PuppetVerbs.Verb(
                    "Subscribe",
                    controls: [
                        "sync.hosted.subscribe.button", "sync.hosted.banner.syncPaused.action",
                    ]
                ) { _ in
                    try unlessBusy()
                    return await PuppetVerbs.begin { await model.subscribe() }
                })
        }
        if model.screen == .subscribe {
            verbs.append(
                PuppetVerbs.Verb(
                    "CheckSubscription", controls: ["sync.hosted.subscribe.checkAgain"]
                ) {
                    try unlessBusy()
                    await model.checkSubscription()
                })
        }
        if model.signingIn || model.checkingOut {
            verbs.append(
                PuppetVerbs.Verb("CancelWaitingForBrowser", controls: ["sync.hosted.cancel"]) {
                    model.cancelWaiting()
                })
        }
        if model.settingUp {
            verbs.append(
                PuppetVerbs.Verb("ToggleOwnServer", controls: ["sync.hosted.useMyOwnServer"]) { _ in
                    model.selfHostedOpen.toggle()
                    return ["open": model.selfHostedOpen]
                })
        }
        return verbs
    }

    @ViewBuilder
    private var bannerSection: some View {
        switch model.banner {
        case .none:
            EmptyView()
        case .syncPaused:
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    Text(localization.localizedText("sync.hosted.banner.syncPaused.title"))
                        .font(.headline)
                        .accessibilityIdentifier("hosted-banner-sync-paused")
                    Text(localization.localizedText("sync.hosted.banner.syncPaused.body"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if model.offersStorePurchase, let offer = model.storeOffer {
                        HostedStoreOfferView(model: model, offer: offer)
                    } else if model.purchaseSurface?.webCheckout == true {
                        Button(localization.localizedText("sync.hosted.banner.syncPaused.action")) {
                            Task { await model.subscribe() }
                        }
                        .disabled(model.busy)
                    } else if model.purchaseSurface?.nameWebsite == true {
                        websiteLine("sync.hosted.subscribe.website")
                    }
                }
            }
        }
    }

    /// The website named in plain text, for a build that may not link to it.
    private func websiteLine(_ key: String) -> some View {
        Text(localization.localizedText(key, arguments: ["site": model.websiteName]))
            .font(.caption)
            .foregroundStyle(.secondary)
            .textSelection(.enabled)
    }

    @ViewBuilder
    private var stepContent: some View {
        switch model.screen {
        case .loading:
            Text(localization.localizedText("sync.hosted.loading"))
                .font(.caption)
                .foregroundStyle(.secondary)
        case .unavailable:
            Text(localization.localizedText("sync.hosted.unavailable"))
                .font(.caption)
                .foregroundStyle(.secondary)
        case .signIn:
            HostedStepHeader(
                title: "sync.hosted.signIn.title", explanation: "sync.hosted.signIn.body")
            Button {
                Task { await model.signIn() }
            } label: {
                Label(
                    localization.localizedText("sync.hosted.signIn.button"),
                    systemImage: "person.crop.circle.badge.checkmark")
            }
            .disabled(model.busy)
            .accessibilityIdentifier("hosted-sign-in")
            Text(
                localization.localizedText(
                    "sync.hosted.signIn.serverLine", arguments: ["server": model.serverURL])
            )
            .font(.caption2)
            .foregroundStyle(.secondary)
            if model.holdsVault {
                forgetVaultRow
            }
        case .pendingDeletion:
            PendingDeletionView(model: model, onSignOut: { await model.signOut() })
        case .chooseRegion:
            RegionStepView(model: model)
        case .subscribe:
            HostedStepHeader(
                title: "sync.hosted.subscribe.title",
                explanation: model.purchaseSurface?.webCheckout == true
                    && !model.offersStorePurchase
                    ? "sync.hosted.subscribe.body" : "sync.hosted.subscribe.store.body")
            // What may be offered is Rust's rule: the App Store everywhere, the
            // web beside it on the US storefront only, and outside the US no
            // word of the web at all (ADR 0005, 0009).
            if model.offersStorePurchase, let offer = model.storeOffer {
                HostedStoreOfferView(model: model, offer: offer)
            } else if model.purchaseSurface?.webCheckout == true {
                Button(localization.localizedText("sync.hosted.subscribe.button")) {
                    Task { await model.subscribe() }
                }
                .disabled(model.busy)
                .accessibilityIdentifier("hosted-subscribe")
            } else if model.purchaseSurface?.nameWebsite == true {
                websiteLine("sync.hosted.subscribe.website")
            }
            if model.storeOfferMissing {
                Text(localization.localizedText("sync.hosted.errors.billingUnavailable"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Button(localization.localizedText("sync.hosted.subscribe.checkAgain")) {
                Task { await model.checkSubscription() }
            }
            .disabled(model.busy)
        case .createVault:
            VaultPasswordStepView(
                purpose: .create,
                minimumLength: model.minimumVaultPasswordLength,
                busy: model.busy,
                onSubmit: { await model.createVault(vaultPassword: $0) }
            )
        case .changeVaultPassword:
            // The same screen, asking for no current secret: this device holds
            // the vault key, and one paired by QR never knew the old password.
            VaultPasswordStepView(
                purpose: .change,
                minimumLength: model.minimumVaultPasswordLength,
                busy: model.busy,
                onSubmit: { await model.changeVaultPassword($0) },
                onCancel: { await model.backToAccount() }
            )
        case .recoveryKey:
            if let recoveryKey = model.recoveryKey {
                RecoveryKeyStepView(
                    recoveryKey: recoveryKey,
                    replaced: model.recoveryKeyReplaced,
                    saved: $model.recoveryKeySaved,
                    busy: model.busy,
                    onCopy: { model.copyRecoveryKey() },
                    onShare: { model.shareRecoveryKey() },
                    onContinue: { await model.continueAfterRecoveryKey() }
                )
            }
        case .unlock:
            UnlockStepView(
                door: model.unlockDoor,
                busy: model.busy,
                pairing: model.pairing,
                pairingPayload: model.pairingPayload,
                pairingExpiresAt: model.pairingExpiresAt,
                onChooseDoor: { model.chooseDoor($0) },
                onVaultPassword: { await model.unlockWithPassword($0) },
                onRecoveryKey: { await model.unlockWithRecoveryKey($0) },
                onShowPairingCode: { await model.showPairingCode() },
                onCancelPairing: { model.cancelPairing() }
            )
        case .account:
            HostedAccountCardView(
                email: model.email,
                regionName: model.account?.region?.name,
                billing: model.billing,
                manageLine: manageLine,
                syncStatus: sync.localizedStatus(localization),
                busy: model.busy,
                onManage: model.mayOpenPortal || model.managesInStore
                    ? { await model.manageSubscription() } : nil,
                onChangeVaultPassword: { model.beginChangeVaultPassword() },
                onNewRecoveryKey: { await model.newRecoveryKey() },
                onScan: { model.openScanner() },
                onDevices: { await model.openDevices() },
                onDeleteAccount: { await model.deleteAccount() },
                onSignOut: { await model.signOut() }
            )
        case .devices:
            DevicesView(model: model)
        }
    }

    /// What the card says about managing a subscription it may not link to:
    /// the website by name where Rust's portal rule says so, or the store a
    /// store subscription is managed in.
    private var manageLine: String? {
        guard let billing = model.billing, !model.mayOpenPortal, !model.managesInStore else {
            return nil
        }
        switch billing.source {
        case .web:
            return localization.localizedText(
                "sync.hosted.account.manageOnWebsite", arguments: ["site": model.websiteName])
        case .appStore:
            return localization.localizedText("sync.hosted.account.managedInAppStore")
        case .play:
            return localization.localizedText("sync.hosted.account.managedInPlay")
        case nil:
            return nil
        }
    }

    /// "Forget this vault", for a device that still holds a vault but is no
    /// longer signed in — one revoked from elsewhere keeps its key, which pins
    /// it to that account. Asks first; the notes stay.
    @ViewBuilder
    private var forgetVaultRow: some View {
        Text(localization.localizedText("sync.hosted.signIn.forgetVault.body"))
            .font(.caption)
            .foregroundStyle(.secondary)
        Button(role: .destructive) {
            confirmingForget = true
        } label: {
            Text(localization.localizedText("sync.hosted.signIn.forgetVault.button"))
        }
        .disabled(model.busy)
        .accessibilityIdentifier("hosted-forget-vault")
        .confirmationDialog(
            localization.localizedText("sync.hosted.signIn.forgetVault.confirmationTitle"),
            isPresented: $confirmingForget,
            titleVisibility: .visible
        ) {
            Button(
                localization.localizedText("sync.hosted.signIn.forgetVault.confirmAction"),
                role: .destructive
            ) {
                Task { await model.forgetVault() }
            }
            Button(localization.localizedText("common.actions.cancel"), role: .cancel) {}
        } message: {
            Text(localization.localizedText("sync.hosted.signIn.forgetVault.confirmationBody"))
        }
    }
}

/// The title and explanation every wizard step opens with.
struct HostedStepHeader: View {
    let title: String
    let explanation: String
    @Environment(\.localization) private var localization

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(localization.localizedText(title))
                .font(.headline)
            Text(localization.localizedText(explanation))
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}
