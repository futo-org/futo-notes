import SwiftUI

/// The App Store purchase wherever the hosted subscription is sold — the
/// subscribe step and the paused-sync banner — with what App Review asks to
/// stand beside it (Guideline 3.1.2): the price and period as the App Store
/// localizes them, how it renews and how to cancel, the Privacy Policy and
/// Terms of Use, and Restore Purchases.
///
/// On the US storefront the web checkout stands beside it with equal weight
/// (ADR 0009, decision 4); anywhere else there is no web at all (ADR 0005).
/// Which of the two show is Rust's `hostedPurchaseSurface`; this only lays out
/// its answer.
struct HostedStoreOfferView: View {
    @ObservedObject var model: HostedSetupModel
    let offer: HostedStoreOffer
    @Environment(\.localization) private var localization

    var body: some View {
        Group {
            if model.purchaseSurface?.webCheckout == true {
                LicenseBuyPair(web: webChoice, appStore: storeChoice, appStoreBusy: model.busy)
            } else {
                Button(localization.localizedText("sync.hosted.subscribe.store.appStoreButton")) {
                    Task { await model.purchaseInStore() }
                }
                .disabled(model.busy)
                .accessibilityIdentifier("hosted-subscribe-app-store")
                Text(price)
                    .font(.subheadline)
                    .accessibilityIdentifier("hosted-subscribe-price")
            }
            Text(localization.localizedText("sync.hosted.subscribe.store.termsAppStore"))
                .font(.caption2)
                .foregroundStyle(.secondary)
            HStack(spacing: 16) {
                Link(
                    localization.localizedText("sync.hosted.subscribe.store.privacyPolicy"),
                    destination: HostedStoreLegal.privacyPolicy)
                Link(
                    localization.localizedText("sync.hosted.subscribe.store.termsOfUse"),
                    destination: HostedStoreLegal.termsOfUse)
            }
            .font(.caption)
            Button(localization.localizedText("sync.hosted.subscribe.store.restore")) {
                Task { await model.restorePurchases() }
            }
            .disabled(model.busy)
            .accessibilityIdentifier("hosted-restore-purchases")
        }
        .puppetVerbs { puppetVerbs }
    }

    private var webChoice: LicenseBuyPair.Choice {
        LicenseBuyPair.Choice(
            title: localization.localizedText("sync.hosted.subscribe.button"),
            caption: localization.localizedText("sync.hosted.subscribe.store.webCaption"),
            leavesApp: true, id: "hosted-subscribe", captionID: "hosted-subscribe-caption",
            action: { Task { await model.subscribe() } })
    }

    private var storeChoice: LicenseBuyPair.Choice {
        LicenseBuyPair.Choice(
            title: localization.localizedText("sync.hosted.subscribe.store.appStoreButton"),
            caption: price, leavesApp: false, id: "hosted-subscribe-app-store",
            captionID: "hosted-subscribe-price",
            action: { Task { await model.purchaseInStore() } })
    }

    private var price: String {
        localization.localizedText(
            "sync.hosted.subscribe.store.price", arguments: ["price": offer.displayPrice])
    }

    /// The store sheet is OS UI: the verb starts the purchase and answers, and
    /// the receipt of a later `look` says how it ended.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        func unlessBusy() throws {
            if model.busy { throw PuppetVerbRefusal(409, "hosted sync is busy") }
        }
        return [
            PuppetVerbs.Verb(
                "SubscribeInStore", controls: ["sync.hosted.subscribe.store.appStoreButton"]
            ) { _ in
                try unlessBusy()
                return await PuppetVerbs.begin { await model.purchaseInStore() }
            },
            PuppetVerbs.Verb(
                "RestorePurchases", controls: ["sync.hosted.subscribe.store.restore"]
            ) { _ in
                try unlessBusy()
                return await PuppetVerbs.begin { await model.restorePurchases() }
            },
        ]
    }
}

/// The two documents App Review wants linked beside an auto-renewable
/// subscription (Guideline 3.1.2(a)).
enum HostedStoreLegal {
    /// Provisional until FUTO publishes the hosted service's privacy policy:
    /// `docs/release/store-submission.md` proposes hosting it on notes.futo.org.
    static let privacyPolicy = URL(string: "https://docs.futo.cloud/legal/privacy")!
    /// Apple's standard licensed application end user license agreement,
    /// which applies while App Store Connect names no custom EULA.
    static let termsOfUse = URL(
        string: "https://www.apple.com/legal/internet-services/itunes/dev/stdeula/")!
}
