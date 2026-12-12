import Foundation
import StoreKit
import StoreKitTest
import Testing

@testable import FutoNotesNative

/// The hosted subscription bought through real StoreKit 2, against the local
/// test environment `StoreKit/FutoNotes.storekit` configures: the purchase
/// sheet completes, the transaction carries this account's `appAccountToken`,
/// and it reaches the submit call. The server is a stand-in, because a local
/// StoreKit transaction is signed by Xcode, not by Apple, and the server's
/// real verifier refuses it; what the stand-in answers decides whether the
/// transaction is finished. One SKTestSession is global to the process, so
/// the suite is serialized and every test starts from a cleared session.
///
/// **The stand-in answers only after StoreKit has settled the transaction.**
/// The local test environment drops a `finish()` that arrives within a
/// millisecond or two of the purchase (or of `AppStore.sync()`): its own
/// bookkeeping for the new transaction lands after the finish and marks it
/// unfinished again, for good (measured on iOS 27.2: 20 of 20 immediate
/// finishes lost, 0 of 20 once `Transaction.unfinished` had been read in
/// between). Production never finishes that fast, because the server's answer
/// is a network round trip, so the stand-in's answer stands for that round
/// trip: it reads `Transaction.unfinished` first, which both settles the
/// transaction and proves it is still unfinished while the server holds it.
@MainActor
@Suite(
    "Hosted App Store subscription (StoreKit)", .serialized,
    .enabled(
        "no local StoreKit test environment on this simulator (runtime must match Xcode's SDK)",
        { await StoreKitTestEnvironment.shouldRun() }))
struct HostedAppStoreStoreKitTests {
    private let token = "0195d2b4-7c3a-7cc0-8000-00000000abcd"

    private func session() async throws -> SKTestSession {
        try #require(
            await StoreKitTestEnvironment.answers(),
            """
            StoreKit's local test environment did not load the product on this simulator: \
            use a simulator runtime matching Xcode's iOS SDK, or set \
            FUTO_STOREKIT_TESTS_OPTIONAL=1 to skip these tests
            """)
        let session = try SKTestSession(configurationFileNamed: "FutoNotes")
        session.resetToDefaultState()
        session.clearTransactions()
        session.disableDialogs = true
        session.askToBuyEnabled = false
        return session
    }

    private func purchase() -> AppStoreHostedPurchase {
        AppStoreHostedPurchase(store: StoreKitHostedAppStore())
    }

    @Test("the product is Rust's id, a monthly subscription, priced by the store")
    func offerLoads() async throws {
        _ = try await session()
        let offer = await purchase().loadOffer()
        #expect(hostedSubscriptionProductId() == "com.futo.notes.sync.monthly")
        #expect(offer?.displayPrice == "$5.75")
    }

    @Test("a purchase reaches the server with this account's token, then is finished")
    func purchaseReachesSubmit() async throws {
        _ = try await session()
        let setup = SettlingSetupClient()

        let outcome = try await purchase().purchase(setup: setup, storeAccountToken: token)

        guard case .submitted = outcome else {
            Issue.record("expected a submitted purchase, got \(outcome)")
            return
        }
        let submitted = try #require(setup.submittedTransactions.first)
        let payload = try Self.payload(submitted)
        #expect(payload["productId"] as? String == hostedSubscriptionProductId())
        #expect((payload["appAccountToken"] as? String)?.lowercased() == token)
        // Unfinished while the server held it; finished once the server answered.
        #expect(setup.unfinishedAtSubmit.map(\.count) == [1])
        #expect(await Self.unfinishedIDs().isEmpty)
    }

    @Test("a refused purchase stays unfinished, and Restore later hands it over and finishes it")
    func refusedStaysUnfinishedUntilRestore() async throws {
        _ = try await session()
        let refusing = SettlingSetupClient()
        refusing.submitFailure = .StoreSubscriptionOwnedElsewhere

        await #expect(throws: HostedError.StoreSubscriptionOwnedElsewhere) {
            try await purchase().purchase(setup: refusing, storeAccountToken: token)
        }
        #expect(refusing.submittedTransactions.count == 1)
        #expect(await Self.unfinishedIDs().count == 1)

        let accepting = SettlingSetupClient()
        let status = try await purchase().restore(setup: accepting)
        #expect(status?.entitled == true)
        #expect(accepting.submittedTransactions.count == 1)
        #expect(accepting.unfinishedAtSubmit.map(\.count) == [1])
        #expect(await Self.unfinishedIDs().isEmpty)
    }

    /// The JWS payload, as the server will read it.
    private static func payload(_ jws: String) throws -> [String: Any] {
        let parts = jws.split(separator: ".")
        try #require(parts.count == 3)
        var base64 = String(parts[1]).replacingOccurrences(of: "-", with: "+")
            .replacingOccurrences(of: "_", with: "/")
        base64 += String(repeating: "=", count: (4 - base64.count % 4) % 4)
        let data = try #require(Data(base64Encoded: base64))
        return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    }

    fileprivate static func unfinishedIDs() async -> [UInt64] {
        var ids: [UInt64] = []
        for await result in Transaction.unfinished
        where result.unsafePayloadValue.productID == hostedSubscriptionProductId() {
            ids.append(result.unsafePayloadValue.id)
        }
        return ids
    }
}

/// The server stand-in for the suite above: it reads what StoreKit holds
/// unfinished as each transaction reaches it, then answers as its parent does.
private final class SettlingSetupClient: StandInHostedSetupClient {
    private(set) var unfinishedAtSubmit: [[UInt64]] = []

    override func submitAppStoreTransaction(signedTransaction: String) async throws
        -> BillingStatus
    {
        unfinishedAtSubmit.append(await HostedAppStoreStoreKitTests.unfinishedIDs())
        return try await super.submitAppStoreTransaction(signedTransaction: signedTransaction)
    }
}
