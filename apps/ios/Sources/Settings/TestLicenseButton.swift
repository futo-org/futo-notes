import SwiftUI

#if DEBUG
    /// Settings' debug switch between Licensed and Unlicensed: enters the staging
    /// test license (`LicenseModel.testLicense`) through the ordinary pasted-pair
    /// path, or removes it again while Licensed.
    struct TestLicenseButton: View {
        @EnvironmentObject private var license: LicenseModel
        @EnvironmentObject private var navigation: AppNavigation
        @Environment(\.localization) private var localization

        private var licensed: Bool { license.view?.status == .licensed }

        var body: some View {
            Button {
                if licensed {
                    license.remove()
                } else {
                    Task { await license.activateTestLicense() }
                }
            } label: {
                Text(
                    localization.localizedText(
                        licensed ? "license.remove" : "settings.debug.testLicense.activate"))
            }
            .disabled(license.busy)
            .puppetVerbs {
                // Licensed, this is the card's Remove, already a verb. The Sync
                // sheet covers Settings without making it disappear.
                guard navigation.sheet == .settings, !licensed else { return [] }
                return [
                    PuppetVerbs.Verb(
                        "ActivateTestLicense", controls: ["settings.debug.testLicense.activate"]
                    ) {
                        if license.busy { throw PuppetVerbRefusal(409, "the license is busy") }
                        await license.activateTestLicense()
                    }
                ]
            }
        }
    }
#endif
