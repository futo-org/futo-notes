import Foundation
import StoreKit

/// Whether the experimental chat feature is offered on this install.
@MainActor
final class ChatGate: ObservableObject {
    static let shared = ChatGate()

    @Published private(set) var isAvailable: Bool

    init() {
        #if FUTO_DEBUG_BUILD
            isAvailable = true
        #else
            // Development- and ad-hoc-signed installs carry this file; App Store and TestFlight
            // re-signing removes it.
            isAvailable =
                Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision") != nil
        #endif
        if !isAvailable {
            Task { await refresh() }
        }
    }

    /// TestFlight installs report the sandbox environment, and so does App Review's run of the
    /// App Store binary, so a reviewer may see the section (off by default, and unusable without
    /// a key). Accepted for now: the review notes must say it is experimental. Anything else (production, Xcode
    /// StoreKit testing, unverified, a throw, offline) leaves the section hidden. It never calls
    /// `AppTransaction.refresh()`, which can prompt for an Apple ID sign-in.
    func refresh() async {
        guard !isAvailable else { return }
        guard case .verified(let transaction)? = try? await AppTransaction.shared else { return }
        if transaction.environment == .sandbox {
            isAvailable = true
        }
    }
}
