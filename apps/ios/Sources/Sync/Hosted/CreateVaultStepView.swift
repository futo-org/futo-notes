import SwiftUI

/// Create the vault: one button and nothing to type.
///
/// There is no password. Rust makes the vault key and a recovery key, and the
/// next screen is the recovery key to save.
struct CreateVaultStepView: View {
    let busy: Bool
    let onCreate: () async -> Void

    @Environment(\.localization) private var localization

    var body: some View {
        HostedStepHeader(
            title: "sync.hosted.createVault.title",
            explanation: "sync.hosted.createVault.body"
        )
        // The step's verbs, on its one row that is always there.
        .puppetVerbs { puppetVerbs }

        Button(
            busy
                ? localization.localizedText("sync.working")
                : localization.localizedText("sync.hosted.createVault.button")
        ) {
            Task { await onCreate() }
        }
        .disabled(busy)
        .accessibilityIdentifier("hosted-create-vault")
    }

    private var puppetVerbs: [PuppetVerbs.Verb] {
        [
            PuppetVerbs.Verb(
                "CreateVault", controls: ["sync.hosted.createVault.button", "sync.working"]
            ) {
                if busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
                await onCreate()
            }
        ]
    }
}
