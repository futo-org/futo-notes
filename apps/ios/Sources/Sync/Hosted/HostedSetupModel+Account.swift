import Foundation

/// The account's lifecycle and how it pays: the region, subscribing within
/// what Rust's purchase rule allows, the portal, deletion with its
/// re-authentication, restore, and the devices list (ADR 0014, decisions 4,
/// 8, 9 and 10).
extension HostedSetupModel {
    func chooseRegion(_ region: Region) {
        errorMessage = nil
        proposedRegion = region
    }

    func cancelRegion() {
        proposedRegion = nil
    }

    /// Sends the region, once confirmed. A region already chosen (by another
    /// device, say) is not a failure: Rust answers with the account as it is.
    func confirmRegion() async {
        guard let region = proposedRegion else { return }
        proposedRegion = nil
        await step { setup in
            self.account = try await setup.chooseRegion(regionId: region.id)
            try await self.readStep(setup)
        }
    }

    /// What this build may offer on the subscribe step, from Rust's one rule.
    var purchaseSurface: HostedPurchaseSurface? {
        guard let billing else { return nil }
        return hostedPurchaseSurface(
            distribution: .iosAppStore, storefrontCountry: storefrontCountry,
            rails: billing.rails)
    }

    /// The hosted website, by name, for the places this build may not link to
    /// it: a person types it into a browser themselves (ADR 0005).
    var websiteName: String { hostedWebsiteName(serverURL) }

    func subscribe() async {
        guard purchaseSurface?.webCheckout == true else { return }
        await step { setup in
            let checkout: String
            do {
                checkout = try await setup.beginCheckout()
            } catch HostedError.AlreadySubscribed {
                try await self.readStep(setup)
                return
            }
            guard let url = URL(string: checkout) else {
                self.errorMessage = LocalizedMessage("sync.hosted.errors.server")
                return
            }
            self.shell.openAuthSheet(url) { setup.cancelWait() }
            self.checkingOut = true
            let outcome = try await setup.awaitEntitled()
            self.checkingOut = false
            self.shell.closeAuthSheet()
            switch outcome {
            case .cancelled:
                return
            case .gaveUp(let status):
                self.billing = status
                self.errorMessage = LocalizedMessage("sync.hosted.errors.checkoutGaveUp")
            case .entitled:
                try await self.readStep(setup)
            }
        }
    }

    /// Reads the account again, for someone who subscribed somewhere this
    /// build cannot link to and came back. A paid App Store purchase whose
    /// submission failed goes to the server again first, so nobody who paid
    /// waits for the next launch to be let in.
    func checkSubscription() async {
        await step { setup in
            if let status = try await self.storePurchase?.submitUnfinished(setup: setup) {
                self.billing = status
            }
            try await self.readStep(setup)
        }
    }

    /// A web subscriber manages it in the web portal where Rust's portal rule
    /// lets this build link to it (US storefront only, ADR 0005); anywhere
    /// else the card names the website. Its own rule, not the checkout flag.
    var mayOpenPortal: Bool {
        billing?.source == .web
            && hostedPortalSurface(
                distribution: .iosAppStore, storefrontCountry: storefrontCountry) == .linkOut
    }

    func manageSubscription() async {
        if managesInStore, let storePurchase {
            await storePurchase.manage()
            return
        }
        guard mayOpenPortal else { return }
        await step { setup in
            let portal = try await setup.billingPortal()
            guard let url = URL(string: portal) else {
                self.errorMessage = LocalizedMessage("sync.hosted.errors.server")
                return
            }
            self.shell.openAuthSheet(url) {}
        }
    }

    /// Schedules the account's deletion, after the view's confirmation. The
    /// server wants a sign-in from the last ten minutes: when it says so, the
    /// sign-in opens with `reauthenticate`, and the delete runs again once the
    /// redirect lands.
    func deleteAccount() async {
        var needsSignIn = false
        await step { setup in
            do {
                _ = try await setup.deleteAccount()
                try await self.readStep(setup)
            } catch HostedError.ReauthenticationRequired {
                needsSignIn = true
            }
        }
        guard needsSignIn else { return }
        await beginSignIn(reauthenticate: true)
    }

    func restoreAccount() async {
        await step { setup in
            self.account = try await setup.restoreAccount()
            try await self.readStep(setup)
        }
    }

    func openDevices() async {
        await step { setup in
            self.devices = try await setup.sessions()
            self.screen = .devices
        }
    }

    /// Signs one device out. This device's own session signs this device out
    /// exactly as Sign out does, and the wizard goes back to sign-in.
    func revokeDevice(_ id: String) async {
        await step { setup in
            switch try await self.revokeEffect(setup, id) {
            case .signedOut:
                try await self.readStep(setup)
            case .revoked:
                self.devices = try await setup.sessions()
            }
        }
    }
}
