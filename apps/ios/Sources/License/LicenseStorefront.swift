import Combine
import StoreKit

/// Observes the App Store storefront for the life of the app. The initial
/// answer is key-only until StoreKit supplies a country.
@MainActor final class LicenseStorefront: ObservableObject {
    @Published private(set) var linkOut = false
    /// The storefront's country (ISO 3166-1 alpha-3), nil while unknown. Hosted
    /// sync's purchase rule reads it too (`hostedPurchaseSurface`).
    @Published private(set) var country: String?

    func observe() async {
        #if FUTO_DEBUG_BUILD
            if let override = Self.debugCountryOverride(ProcessInfo.processInfo.arguments) {
                country = override
                linkOut = licenseLinkOut(
                    platform: .ios, storefrontCountry: override, buildAllows: true)
                return
            }
        #endif

        country = await Storefront.current?.countryCode
        linkOut = licenseLinkOut(
            platform: .ios, storefrontCountry: country, buildAllows: true)
        for await storefront in Storefront.updates {
            country = storefront.countryCode
            linkOut = licenseLinkOut(
                platform: .ios, storefrontCountry: storefront.countryCode, buildAllows: true)
        }
    }

    #if FUTO_DEBUG_BUILD
        /// QA may choose a country without signing a simulator into an App Store account.
        static func debugCountryOverride(_ arguments: [String]) -> String?? {
            guard let flag = arguments.firstIndex(of: "-FUTOLicenseStorefront"),
                arguments.indices.contains(flag + 1)
            else { return nil }
            let value = arguments[flag + 1]
            guard ["USA", "FRA", "none"].contains(value) else { return nil }
            return .some(value == "none" ? nil : value)
        }
    #endif
}
