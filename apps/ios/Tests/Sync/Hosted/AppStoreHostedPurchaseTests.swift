import Foundation
import Testing

@testable import FutoNotesNative

/// The rules that keep a paid App Store purchase from being lost, over a fake
/// App Store: a transaction is finished only after the server answered 2xx
/// for it, a refusal leaves it for a later launch and says why, and Restore
/// hands the account's subscription to the server again. StoreKit itself is
/// `HostedAppStoreStoreKitTests`.
@MainActor
@Suite("Hosted App Store purchase")
struct AppStoreHostedPurchaseTests {
    private let token = "0195d2b4-7c3a-7cc0-8000-000000000001"

    @Test("a purchase names the account, goes to the server, and is finished after its 2xx")
    func purchaseSubmitsThenFinishes() async throws {
        let store = FakeAppStore()
        let bought = store.transaction(1)
        store.purchaseResult = .purchased(bought.transaction)
        let setup = StandInHostedSetupClient()
        bought.onFinish = { #expect(setup.submittedTransactions == ["jws-1"]) }

        let outcome = try await purchase(store).purchase(setup: setup, storeAccountToken: token)

        #expect(store.appAccountTokens == [UUID(uuidString: token)])
        #expect(setup.submittedTransactions == ["jws-1"])
        #expect(bought.finished)
        guard case .submitted(let status) = outcome else {
            Issue.record("expected the server's billing, got \(outcome)")
            return
        }
        #expect(status.entitled)
    }

    @Test("a refused submission leaves the transaction unfinished and is the error")
    func refusalLeavesItUnfinished() async throws {
        let store = FakeAppStore()
        let bought = store.transaction(1)
        store.purchaseResult = .purchased(bought.transaction)
        let setup = StandInHostedSetupClient()
        setup.submitFailure = .StoreSubscriptionOwnedElsewhere

        await #expect(throws: HostedError.StoreSubscriptionOwnedElsewhere) {
            try await purchase(store).purchase(setup: setup, storeAccountToken: token)
        }
        #expect(setup.submittedTransactions == ["jws-1"])
        #expect(!bought.finished)
    }

    @Test("the subscribe step says a subscription owned elsewhere belongs to another account")
    func ownedElsewhereIsSaid() async throws {
        let store = FakeAppStore()
        let bought = store.transaction(1)
        store.purchaseResult = .purchased(bought.transaction)
        let setup = StandInHostedSetupClient()
        setup.signedIn = true
        setup.submitFailure = .StoreSubscriptionOwnedElsewhere
        let model = wizard(setup, store: store)
        await model.load()
        #expect(model.screen == .subscribe)
        #expect(model.offersStorePurchase)

        await model.purchaseInStore()

        #expect(model.errorMessage?.path == "sync.hosted.errors.storeSubscriptionOwnedElsewhere")
        #expect(!bought.finished)
        #expect(model.screen == .subscribe)
    }

    @Test("a pending or cancelled purchase sends nothing to the server")
    func pendingAndCancelledSendNothing() async throws {
        let setup = StandInHostedSetupClient()
        for (result, expected) in [
            (HostedAppStoreResult.pending, StorePurchaseOutcome.pending),
            (.cancelled, .cancelled),
        ] {
            let store = FakeAppStore()
            store.purchaseResult = result
            #expect(
                try await purchase(store).purchase(setup: setup, storeAccountToken: token)
                    == expected)
        }
        #expect(setup.submittedTransactions.isEmpty)
    }

    @Test("a token that is not a UUID buys nothing")
    func malformedTokenBuysNothing() async {
        let store = FakeAppStore()
        await #expect(throws: HostedError.self) {
            try await purchase(store).purchase(
                setup: StandInHostedSetupClient(), storeAccountToken: "token")
        }
        #expect(store.appAccountTokens.isEmpty)
    }

    @Test("restore syncs the App Store, then hands the account's subscription to the server")
    func restoreResubmits() async throws {
        let store = FakeAppStore()
        let held = store.transaction(7)
        store.current = [held.transaction]
        let setup = StandInHostedSetupClient()

        let status = try await purchase(store).restore(setup: setup)

        #expect(store.syncs == 1)
        #expect(setup.submittedTransactions == ["jws-7"])
        #expect(held.finished)
        #expect(status?.entitled == true)
    }

    @Test("restore with nothing held answers nil, and a refusal is the error")
    func restoreNothingOrRefused() async throws {
        let empty = FakeAppStore()
        #expect(try await purchase(empty).restore(setup: StandInHostedSetupClient()) == nil)

        let store = FakeAppStore()
        let held = store.transaction(7)
        store.current = [held.transaction]
        let setup = StandInHostedSetupClient()
        setup.submitFailure = .StoreSubscriptionOwnedElsewhere
        await #expect(throws: HostedError.StoreSubscriptionOwnedElsewhere) {
            try await purchase(store).restore(setup: setup)
        }
        #expect(!held.finished)
    }

    @Test("I've subscribed hands a purchase whose submit failed to the server again, unprompted")
    func checkAgainResubmitsUnfinished() async throws {
        let store = FakeAppStore()
        let bought = store.transaction(3)
        store.unfinished = [bought.transaction]
        let setup = StandInHostedSetupClient()
        setup.signedIn = true
        let model = wizard(setup, store: store)
        await model.load()
        #expect(model.screen == .subscribe)

        await model.checkSubscription()

        #expect(store.syncs == 0)
        #expect(setup.submittedTransactions == ["jws-3"])
        #expect(bought.finished)
        #expect(model.screen == .createVault)
    }

    @Test("restore runs even when the Apple Account sign-in is cancelled")
    func restoreAfterCancelledSync() async throws {
        let store = FakeAppStore()
        store.syncFailure = CancellationError()
        let held = store.transaction(7)
        store.current = [held.transaction]
        _ = try await purchase(store).restore(setup: StandInHostedSetupClient())
        #expect(held.finished)
    }

    @Test("the launch listener submits each transaction and finishes only those the server took")
    func listenerSubmitsAndFinishes() async throws {
        let store = FakeAppStore()
        let renewed = store.transaction(1)
        let refused = store.transaction(2)
        let setup = RefusingSecond()
        var submitted = 0
        let listening = Task {
            await purchase(store).listen(makeSetup: { setup }, submitted: { submitted += 1 })
        }
        store.deliver(renewed.transaction)
        store.deliver(refused.transaction)
        store.endUpdates()
        await listening.value

        #expect(setup.submittedTransactions == ["jws-1", "jws-2"])
        #expect(renewed.finished)
        #expect(!refused.finished)
        #expect(submitted == 1)
    }

    @Test("with no hosted setup the listener leaves every transaction for a later launch")
    func listenerWithoutSetup() async {
        let store = FakeAppStore()
        let renewed = store.transaction(1)
        let listening = Task { await purchase(store).listen(makeSetup: { nil }) }
        store.deliver(renewed.transaction)
        store.endUpdates()
        await listening.value
        #expect(!renewed.finished)
    }

    @Test("Manage opens the App Store's screen for an App Store subscription only")
    func manageInStore() async throws {
        let store = FakeAppStore()
        let setup = StandInHostedSetupClient()
        setup.signedIn = true
        setup.vaultHasKeyMaterial = true
        setup.deviceHoldsKey = true
        setup.entitled = true
        setup.source = .appStore
        let model = wizard(setup, store: store)
        await model.load()
        #expect(model.managesInStore)
        await model.manageSubscription()
        #expect(store.manageOpened == 1)
        #expect(!setup.calls.contains("billingPortal"))
    }

    private func purchase(_ store: FakeAppStore) -> AppStoreHostedPurchase {
        AppStoreHostedPurchase(productID: "com.futo.notes.sync.monthly", store: store)
    }

    private func wizard(_ setup: StandInHostedSetupClient, store: FakeAppStore)
        -> HostedSetupModel
    {
        setup.storeAccountToken = token
        return HostedSetupModel(
            makeSetup: { setup },
            shell: SilentHostedSetupShell(),
            signOutEffect: { _ in },
            forgetEffect: { _ in },
            connectEffect: { _ in },
            storePurchase: purchase(store),
            probe: { _ in .hosted(sellsSubscriptions: true) })
    }
}

/// The server taking the first submission and refusing the next.
private final class RefusingSecond: StandInHostedSetupClient {
    override func submitAppStoreTransaction(signedTransaction: String) async throws
        -> BillingStatus
    {
        submitFailure = submittedTransactions.isEmpty ? nil : .Network(reason: "offline")
        return try await super.submitAppStoreTransaction(signedTransaction: signedTransaction)
    }
}

@MainActor
private final class FakeAppStore: HostedAppStore {
    final class Bought {
        var finished = false
        var onFinish: () -> Void = {}
        var transaction: HostedAppStoreTransaction!
    }

    var purchaseResult: HostedAppStoreResult = .cancelled
    var current: [HostedAppStoreTransaction] = []
    var syncFailure: Error?
    private(set) var appAccountTokens: [UUID] = []
    private(set) var syncs = 0
    private(set) var manageOpened = 0
    private var stream: AsyncStream<HostedAppStoreTransaction>.Continuation?
    private lazy var updatesStream = AsyncStream<HostedAppStoreTransaction> { stream = $0 }

    func transaction(_ id: UInt64) -> Bought {
        let bought = Bought()
        bought.transaction = HostedAppStoreTransaction(
            id: id, signedTransaction: "jws-\(id)",
            finish: {
                bought.onFinish()
                bought.finished = true
            })
        return bought
    }

    func deliver(_ transaction: HostedAppStoreTransaction) {
        _ = updatesStream
        stream?.yield(transaction)
    }

    func endUpdates() {
        _ = updatesStream
        stream?.finish()
    }

    func offer(productID: String) async -> HostedStoreOffer? {
        HostedStoreOffer(displayPrice: "$5.75")
    }

    func purchase(productID: String, appAccountToken: UUID) async throws -> HostedAppStoreResult {
        appAccountTokens.append(appAccountToken)
        return purchaseResult
    }

    func sync() async throws {
        syncs += 1
        if let syncFailure { throw syncFailure }
    }

    func currentTransactions(productID: String) async -> [HostedAppStoreTransaction] { current }

    var unfinished: [HostedAppStoreTransaction] = []
    func unfinishedTransactions(productID: String) async -> [HostedAppStoreTransaction] {
        unfinished
    }

    func updates(productID: String) -> AsyncStream<HostedAppStoreTransaction> { updatesStream }

    func showManageSubscriptions() async { manageOpened += 1 }
}

@MainActor
private final class SilentHostedSetupShell: HostedSetupShell {
    var deviceName: String { "Test iPhone (iOS)" }
    func openSignInSheet(_ url: URL, callbackScheme: String, onFinish: @escaping (URL?) -> Void) {}
    func openAuthSheet(_ url: URL, onDismiss: @escaping () -> Void) {}
    func closeAuthSheet() {}
    func copyToPasteboard(_ text: String) {}
    func share(_ text: String) {}
    func announce(_ message: LocalizedMessage) {}
}
