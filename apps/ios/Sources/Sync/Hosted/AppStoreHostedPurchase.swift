import Foundation

/// One App Store transaction for the subscription, as the purchase rules need
/// it: what to hand the server, and how to finish it once the server has it.
struct HostedAppStoreTransaction {
    let id: UInt64
    /// The transaction's `jwsRepresentation`, which the server verifies.
    let signedTransaction: String
    let finish: @MainActor () async -> Void
}

enum HostedAppStoreResult {
    case purchased(HostedAppStoreTransaction)
    case pending
    case cancelled
}

/// StoreKit, as far as the hosted subscription uses it. A port so the rules in
/// `AppStoreHostedPurchase` run in tests without the App Store; the live one
/// is `StoreKitHostedAppStore`.
@MainActor
protocol HostedAppStore: AnyObject {
    func offer(productID: String) async -> HostedStoreOffer?
    func purchase(productID: String, appAccountToken: UUID) async throws -> HostedAppStoreResult
    /// `AppStore.sync()`.
    func sync() async throws
    /// The transactions that entitle this Apple Account to the product now.
    func currentTransactions(productID: String) async -> [HostedAppStoreTransaction]
    /// `Transaction.unfinished`: bought, not yet taken by the server.
    func unfinishedTransactions(productID: String) async -> [HostedAppStoreTransaction]
    /// Renewals, purchases made elsewhere (another device, Ask to Buy), and
    /// every transaction still unfinished when the app launches.
    func updates(productID: String) -> AsyncStream<HostedAppStoreTransaction>
    func showManageSubscriptions() async
}

/// The hosted subscription bought through StoreKit 2 (plan M5, ADR 0014
/// decision 8).
///
/// **A paid purchase is never lost.** A transaction is finished only after the
/// server has answered 2xx for it, so a crash, a lost network or a refusal
/// between the purchase and that answer leaves it unfinished, and StoreKit
/// hands an unfinished transaction to `Transaction.updates` again at the next
/// launch, where `listen` submits it. The server also hears of every purchase
/// from Apple's own notifications, by the `appAccountToken` set here.
@MainActor
final class AppStoreHostedPurchase: HostedStorePurchase {
    let productID: String
    private let store: HostedAppStore

    init(productID: String = hostedSubscriptionProductId(), store: HostedAppStore) {
        self.productID = productID
        self.store = store
    }

    /// The app's one instance, shared by the wizard and the launch listener.
    static let live = AppStoreHostedPurchase(store: StoreKitHostedAppStore())

    func loadOffer() async -> HostedStoreOffer? {
        await store.offer(productID: productID)
    }

    func purchase(setup: HostedSetupClientProtocol, storeAccountToken: String) async throws
        -> StorePurchaseOutcome
    {
        // The server's token is a UUID, which is all `appAccountToken` takes.
        guard let token = UUID(uuidString: storeAccountToken) else {
            throw HostedError.Server(reason: "store_account_token is not a UUID")
        }
        switch try await store.purchase(productID: productID, appAccountToken: token) {
        case .purchased(let transaction):
            return .submitted(try await submit(transaction, setup: setup))
        case .pending:
            return .pending
        case .cancelled:
            return .cancelled
        }
    }

    func restore(setup: HostedSetupClientProtocol) async throws -> BillingStatus? {
        do {
            try await store.sync()
        } catch {
            // A cancelled Apple Account sign-in still leaves what this device
            // already knows the account holds.
            NSLog("[hosted] App Store sync failed: %@", "\(error)")
        }
        return try await submitAll(
            await store.currentTransactions(productID: productID), setup: setup)
    }

    func submitUnfinished(setup: HostedSetupClientProtocol) async throws -> BillingStatus? {
        try await submitAll(await store.unfinishedTransactions(productID: productID), setup: setup)
    }

    /// Every one goes to the server; the last answer wins, and the first
    /// refusal is the error only when none was taken.
    private func submitAll(
        _ transactions: [HostedAppStoreTransaction], setup: HostedSetupClientProtocol
    ) async throws -> BillingStatus? {
        var status: BillingStatus?
        var refusal: Error?
        for transaction in transactions {
            do {
                status = try await submit(transaction, setup: setup)
            } catch {
                refusal = refusal ?? error
            }
        }
        if let status { return status }
        if let refusal { throw refusal }
        return nil
    }

    func manage() async {
        await store.showManageSubscriptions()
    }

    /// Hands one transaction to the server, and finishes it only once the
    /// server has bound it. Anything thrown leaves it unfinished.
    func submit(_ transaction: HostedAppStoreTransaction, setup: HostedSetupClientProtocol)
        async throws -> BillingStatus
    {
        let status = try await setup.submitAppStoreTransaction(
            signedTransaction: transaction.signedTransaction)
        await transaction.finish()
        return status
    }

    /// For the life of the app, from launch: every renewal, every purchase
    /// made elsewhere, and every transaction a crash or a refusal left
    /// unfinished goes to the server. `makeSetup` is nil when hosted sync is
    /// not set up here; the transaction then stays unfinished for a later
    /// launch. `submitted` runs after each one the server took.
    func listen(
        makeSetup: @escaping () -> HostedSetupClientProtocol?,
        submitted: @escaping () -> Void = {}
    ) async {
        for await transaction in store.updates(productID: productID) {
            guard let setup = makeSetup() else { continue }
            do {
                _ = try await submit(transaction, setup: setup)
                submitted()
            } catch {
                NSLog(
                    "[hosted] App Store transaction %llu left unfinished: %@", transaction.id,
                    "\(error)")
            }
        }
    }
}

extension Notification.Name {
    /// A store transaction reached the server outside the wizard, so the
    /// account's billing may have changed under an open screen.
    static let hostedBillingChanged = Notification.Name("FutoHostedBillingChanged")
    /// The hosted session ended from Devices & access (this device removed, or
    /// its sign-in refused): the hosted screen reads where it stands again.
    static let hostedSessionChanged = Notification.Name("FutoHostedSessionChanged")
}
