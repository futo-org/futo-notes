# Buying hosted sync in the App Store, on iOS

The App Store half of [Log in with FUTO, on iOS](hosted-sync-ios.md): its story 7, steps
19 to 25. It needs a sandbox Apple Account and the staging server; the rest of that
story's setup applies.

The local test stack has no App Store provider (`rails.app_store` is false, so the
button never shows), and a local StoreKit transaction is signed by Xcode, not by Apple,
so the server's verifier refuses it. What the simulator can prove is automated:
`AppStoreHostedPurchaseTests` (the rules, over a fake App Store) and
`HostedAppStoreStoreKitTests` (real StoreKit 2 against `apps/ios/StoreKit/FutoNotes.storekit`:
the sheet completes, the transaction carries `appAccountToken`, reaches the submit call,
and is finished only after a 2xx). Everything below needs the real thing.

**Needs:** a TestFlight build of `com.futo.notes` (sandbox purchases in a production
build) or a device dev build signed for a `.dev` app that also exists in App Store
Connect; `com.futo.notes.sync.monthly` created in App Store Connect as an
auto-renewable subscription in its own group, $5.75/month, Family Sharing **off**, with
the Paid Apps agreement in force; two sandbox Apple Accounts (one with a US storefront,
one not); and the staging server (`notes-staging.futo.cloud`) configured with
the App Store provider (bundle id, issuer, key id, `.p8`, the product id, sandbox
accepted) and App Store Server Notifications v2 pointed at it. Sandbox renews monthly
every 5 minutes.

19. **US storefront, a new account.** Sign in as a new staging account and choose a
    region. The subscribe step shows **Subscribe in the App Store** alone (no web button),
    the store's caption _$5.75 a month_ under it, the renewal terms, **Privacy Policy**,
    **Terms of Use** and **Restore Purchases**. Tap the App Store button (`SubscribeInStore`), buy with the US sandbox
    account. The wizard moves to **Choose a vault password** with no **I've subscribed**
    tap; on the server the entitlement row is `app_store`, `sandbox`, bound to this
    account. Expect: the account card says _Bought in the App Store_ and **Manage
    subscription** opens Apple's subscriptions sheet.
20. **Another storefront.** Same with the non-US sandbox account (Settings → App Store →
    Sandbox Account). Expect: the same step as in the US, and no word of the website
    anywhere on the step or the banner (ADR 0005).
21. **Killed between the purchase and the submit.** Turn on airplane mode after the
    StoreKit sheet's confirmation and before the server answers (or kill the app the
    moment the sheet closes). Expect: an error on the step, the account still not
    entitled. Turn the network back on and relaunch: the launch listener submits the
    unfinished transaction, the server binds it, and the wizard (or the next Sync screen
    load) is past the subscribe step. In Xcode's transaction manager, or with a debug
    log, the transaction is finished only after that.
22. **The subscription belongs to another FUTO account.** Sign out, sign in as a second
    staging account on the same Apple Account, and tap **Restore Purchases**. Expect:
    _This store subscription belongs to another FUTO account. Sign in with that account
    to use it._ — no account named, nothing moved on the server, the transaction left
    as it was. Tapping the App Store button again shows Apple's "already subscribed".
23. **Restore on a second device.** On another iPhone with the same sandbox Apple
    Account and the first FUTO account, **Restore Purchases** finds the subscription and
    the wizard moves on.
24. **A renewal while the app is closed, and a lapse.** Leave it for two sandbox
    renewals, then cancel in Apple's sheet and wait out the period. Expect: renewals
    keep `expires_at` moving with no app open (Server Notifications); after the lapse
    the next write raises **Sync paused**, whose App Store button buys again.
25. **Ask to Buy.** With a sandbox child account under Ask to Buy, the purchase says
    _Your purchase is waiting for approval…_ and nothing changes; approving it lands the
    transaction on the launch listener, which submits it.

**Still open after this story:** App Review's acceptance of the disclosures, the
Privacy Policy URL (provisional), and refund handling (`REFUND` notification → the
account lapses) on a real refund.
