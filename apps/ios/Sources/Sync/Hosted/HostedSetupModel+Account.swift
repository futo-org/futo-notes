import Foundation

/// The account's lifecycle and how it pays: the region, the App Store
/// subscription Rust's purchase rule allows, managing it, deletion with its
/// re-authentication, and restore (ADR 0014, decisions 4, 8 and 9). Devices
/// are Devices & access.
extension HostedSetupModel {
    /// Sends the region the person tapped. A region already chosen (by another
    /// device, say) is not a failure: Rust answers with the account as it is.
    func chooseRegion(_ region: Region) async {
        errorMessage = nil
        await step { setup in
            self.account = try await setup.chooseRegion(regionId: region.id)
            try await self.readStep(setup)
        }
    }

    /// What this build may offer on the subscribe step, from Rust's one rule.
    var purchaseSurface: HostedPurchaseSurface? {
        guard let billing else { return nil }
        return hostedPurchaseSurface(distribution: .iosAppStore, rails: billing.rails)
    }

    /// The hosted website, by name, for a web subscriber: this build never
    /// links to it, so a person types it into a browser themselves (ADR 0005).
    var websiteName: String { hostedWebsiteName(serverURL) }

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

    /// A subscription bought in the App Store opens the App Store's own
    /// screen. A web one is managed on the website, which the account card
    /// names: Rust's portal rule never lets this build link to it.
    func manageSubscription() async {
        guard managesInStore, let storePurchase else { return }
        await storePurchase.manage()
    }

    /// The FUTO account's own management page (profile, email, password) for
    /// the account this device is signed in to, in the auth sheet so it finds
    /// that web session. Its Done button closes the sheet.
    func manageFutoAccount() {
        guard let sub = account?.sub, !sub.isEmpty, let setup else { return }
        openAccountPage { try setup.accountPage(sub: sub, redirectUri: Self.returnUri) }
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

    /// Reads where the account stands again, after Devices & access ended or
    /// signed out this device's session: Rust's step is the whole answer, so
    /// a signed-out device lands on sign-in.
    func refreshStep() async {
        await step { setup in try await self.readStep(setup) }
    }
}
