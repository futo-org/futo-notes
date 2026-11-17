import Foundation

/// How a store purchase ended, as far as the subscribe step needs to know.
enum StorePurchaseOutcome: Equatable {
    /// The server bound the purchase to this account and answered its billing.
    case submitted(BillingStatus)
    /// Waiting on someone else (Ask to Buy) or on the payment. The purchase
    /// arrives later through the transaction listener; nothing changes yet.
    case pending
    /// The person backed out of the store's sheet.
    case cancelled
}

/// What the store says about the subscription, for the disclosures App Review
/// asks for beside the button (Guideline 3.1.2): its price, as the store
/// localizes it. Only a one-month subscription is offered, because that is
/// what the copy around the button says.
struct HostedStoreOffer: Equatable {
    let displayPrice: String
}

/// The App Store purchase of the hosted subscription.
///
/// Rust decides whether this build may sell through the App Store at all
/// (`hostedPurchaseSurface`, ADR 0014 decision 8); this is only the purchase.
/// `AppStoreHostedPurchase` is the one implementation: StoreKit 2 with the
/// account's `storeAccountToken` as `appAccountToken`, the transaction's
/// `jwsRepresentation` handed to `setup.submitAppStoreTransaction`, and
/// `finish()` only once the server has answered 2xx.
@MainActor
protocol HostedStorePurchase: AnyObject {
    /// The product as the store sells it, or nil when it does not load: then
    /// there is no store button to draw.
    func loadOffer() async -> HostedStoreOffer?
    func purchase(setup: HostedSetupClientProtocol, storeAccountToken: String) async throws
        -> StorePurchaseOutcome
    /// Restore Purchases: the subscription this Apple Account holds, handed to
    /// the server again. Nil when it holds none.
    func restore(setup: HostedSetupClientProtocol) async throws -> BillingStatus?
    /// A purchase the server has not taken yet — a submit that failed, in this
    /// session — handed over again, with no Apple Account prompt. Nil when
    /// there is none.
    func submitUnfinished(setup: HostedSetupClientProtocol) async throws -> BillingStatus?
    /// The App Store's own subscription screen.
    func manage() async
}

extension HostedSetupModel {
    /// Whether the subscribe step shows the App Store button: Rust's rule
    /// allows it, and the product loaded, so its price can stand beside it.
    var offersStorePurchase: Bool {
        purchaseSurface?.appStore == true && storeOffer != nil
    }

    /// The rule lets this build sell through the App Store but the product
    /// did not load, so the step says the store cannot sell it right now
    /// rather than leaving no way forward unexplained.
    var storeOfferMissing: Bool {
        purchaseSurface?.appStore == true && storePurchase != nil && storeOffer == nil && !busy
    }

    /// A subscription bought in the App Store is managed in the App Store's
    /// own screen, which this build can open.
    var managesInStore: Bool {
        billing?.source == .appStore && storePurchase != nil
    }

    func loadStoreOffer() async {
        guard let storePurchase, storeOffer == nil, purchaseSurface?.appStore == true else {
            return
        }
        storeOffer = await storePurchase.loadOffer()
    }

    func purchaseInStore() async {
        guard offersStorePurchase, let storePurchase, let billing else { return }
        await step { setup in
            switch try await storePurchase.purchase(
                setup: setup, storeAccountToken: billing.storeAccountToken)
            {
            case .submitted(let status):
                self.billing = status
                try await self.readStep(setup)
            case .pending:
                self.shell.announce(LocalizedMessage("sync.hosted.subscribe.store.pending"))
            case .cancelled:
                return
            }
        }
    }

    /// Restore Purchases. `AppStore.sync()` may ask for the Apple Account's
    /// password, which is why only this tap runs it.
    func restorePurchases() async {
        guard let storePurchase else { return }
        await step { setup in
            guard let status = try await storePurchase.restore(setup: setup) else {
                self.shell.announce(LocalizedMessage("sync.hosted.subscribe.store.restoreNothing"))
                return
            }
            self.billing = status
            try await self.readStep(setup)
        }
    }
}
