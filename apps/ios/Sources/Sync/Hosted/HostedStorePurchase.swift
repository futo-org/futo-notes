import Foundation

/// The App Store purchase sheet for the hosted subscription — **the hook M5
/// fills in.**
///
/// Rust decides whether this build may sell through the App Store at all
/// (`hostedPurchaseSurface`, ADR 0014 decision 8); this is only the sheet. An
/// implementation runs StoreKit 2's `purchase(options: [.appAccountToken(…)])`
/// with the account's `storeAccountToken`, hands the transaction's
/// `jwsRepresentation` to `setup.submitAppStoreTransaction`, and calls
/// `finish()` only after that answers. `HostedSetupModel.purchaseInStore`
/// calls it and re-reads the step afterwards; a nil result means the person
/// backed out of the sheet.
///
/// Until M5 there is no implementation, `HostedSetupModel.storePurchase` is
/// nil, and the subscribe step offers only what needs no store SDK: the web
/// checkout where Rust allows a link, or the website named in plain text.
@MainActor
protocol HostedStorePurchase: AnyObject {
    func purchase(setup: HostedSetupClientProtocol, storeAccountToken: String) async throws
        -> BillingStatus?
}

extension HostedSetupModel {
    /// Whether the subscribe step shows the App Store button: Rust's rule
    /// allows it and this build has a purchase sheet to run.
    var offersStorePurchase: Bool {
        purchaseSurface?.appStore == true && storePurchase != nil
    }

    func purchaseInStore() async {
        guard offersStorePurchase, let storePurchase, let billing else { return }
        await step { setup in
            guard
                try await storePurchase.purchase(
                    setup: setup, storeAccountToken: billing.storeAccountToken) != nil
            else { return }
            try await self.readStep(setup)
        }
    }
}
