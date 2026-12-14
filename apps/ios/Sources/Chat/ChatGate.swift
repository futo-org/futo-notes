import Foundation
import MarketplaceKit

/// Whether the experimental chat feature is offered on this install.
///
/// Two locks, both required in a release build. The compile condition `FUTO_CHAT` is set only
/// for Debug and for the TestFlight dogfood archive (`apps/ios/project.yml`,
/// `ci/cirrus/ios-build.yml`); a stable archive, the one App Review and the App Store get,
/// compiles none of chat's entry points in, and `isAvailable` is a constant `false` there. A
/// release build that does carry the condition must also be a TestFlight install
/// (`AppDistributor.current`); any other answer, or none, keeps chat hidden.
@MainActor
final class ChatGate: ObservableObject {
    static let shared = ChatGate()

    @Published private(set) var isAvailable: Bool

    init() {
        #if FUTO_DEBUG_BUILD
            isAvailable = true
        #elseif FUTO_CHAT
            isAvailable = false
            Task { await refresh() }
        #else
            isAvailable = false
        #endif
    }

    #if FUTO_CHAT && !FUTO_DEBUG_BUILD
        /// Asks the system where this install came from, once per launch.
        private func refresh() async {
            let distributor: AppDistributor?
            do {
                distributor = try await AppDistributor.current
            } catch {
                distributor = nil
            }
            isAvailable = Self.allows(distributor)
        }
    #endif

    /// The release-build verdict: a TestFlight install, nothing else. The App Store (App Review
    /// runs the App Store binary), an alternative marketplace, the web, `other` (development,
    /// ad hoc, enterprise and re-signed installs) and a failed lookup (`nil`) all fail closed.
    nonisolated static func allows(_ distributor: AppDistributor?) -> Bool {
        guard let distributor else { return false }
        switch distributor {
        case .testFlight: return true
        default: return false
        }
    }
}
