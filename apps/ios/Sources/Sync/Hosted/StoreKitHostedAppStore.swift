import StoreKit
import UIKit

/// StoreKit 2 for the hosted subscription, and nothing else: no decision about
/// what a transaction means is made here. Both a verified and an unverified
/// transaction go to the server, which verifies it with Apple itself; a paid
/// purchase this device could not verify is still the server's to judge.
@MainActor
final class StoreKitHostedAppStore: HostedAppStore {
    private var products: [String: Product] = [:]

    func offer(productID: String) async -> HostedStoreOffer? {
        guard let product = await product(productID),
            let period = product.subscription?.subscriptionPeriod,
            period.unit == .month, period.value == 1
        else { return nil }
        return HostedStoreOffer(displayPrice: product.displayPrice)
    }

    func purchase(productID: String, appAccountToken: UUID) async throws -> HostedAppStoreResult {
        guard let product = await product(productID) else { throw HostedError.BillingUnavailable }
        let result: Product.PurchaseResult
        do {
            result = try await product.purchase(options: [.appAccountToken(appAccountToken)])
        } catch {
            NSLog("[hosted] App Store purchase failed: %@", "\(error)")
            throw HostedError.BillingUnavailable
        }
        switch result {
        case .success(let verification):
            return .purchased(Self.transaction(verification))
        case .pending:
            return .pending
        case .userCancelled:
            return .cancelled
        @unknown default:
            return .cancelled
        }
    }

    func sync() async throws {
        try await AppStore.sync()
    }

    func currentTransactions(productID: String) async -> [HostedAppStoreTransaction] {
        var found: [HostedAppStoreTransaction] = []
        // `currentEntitlements(for:)` is iOS 18.4; the app targets 18.0.
        for await verification in Transaction.currentEntitlements
        where verification.unsafePayloadValue.productID == productID {
            found.append(Self.transaction(verification))
        }
        return found
    }

    func unfinishedTransactions(productID: String) async -> [HostedAppStoreTransaction] {
        var found: [HostedAppStoreTransaction] = []
        for await verification in Transaction.unfinished
        where verification.unsafePayloadValue.productID == productID {
            found.append(Self.transaction(verification))
        }
        return found
    }

    func updates(productID: String) -> AsyncStream<HostedAppStoreTransaction> {
        AsyncStream { continuation in
            let task = Task {
                for await verification in Transaction.updates
                where verification.unsafePayloadValue.productID == productID {
                    continuation.yield(Self.transaction(verification))
                }
                continuation.finish()
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    func showManageSubscriptions() async {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let active = scenes.first { $0.activationState == .foregroundActive }
        guard let scene = active ?? scenes.first else { return }
        do {
            try await AppStore.showManageSubscriptions(in: scene)
        } catch {
            NSLog("[hosted] App Store subscriptions screen failed: %@", "\(error)")
        }
    }

    private func product(_ productID: String) async -> Product? {
        if let product = products[productID] { return product }
        do {
            let product = try await Product.products(for: [productID]).first
            products[productID] = product
            return product
        } catch {
            NSLog("[hosted] App Store product failed to load: %@", "\(error)")
            return nil
        }
    }

    private static func transaction(_ verification: VerificationResult<Transaction>)
        -> HostedAppStoreTransaction
    {
        let transaction = verification.unsafePayloadValue
        return HostedAppStoreTransaction(
            id: transaction.id,
            signedTransaction: verification.jwsRepresentation,
            finish: { await transaction.finish() })
    }
}
