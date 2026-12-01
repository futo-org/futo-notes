# Log in with FUTO, on iOS

## Why a person, not a test

Six things in this flow only exist on a device:

- the **`ASWebAuthenticationSession`** sheet that sign-in, checkout and the customer
  portal open in, with the system's consent alert in front of it, and the sheet catching
  the redirect to this build's own scheme (`tech.futo.notes` in release builds,
  `tech.futo.notes.dev` in dev builds) and handing it back;
- the **Keychain** items: the vault key, the session token, the rotating storage refresh
  token, the sign-in in progress and the vault's account, each under
  `<slot>|<server>|<root>`. All are written in place (`SecItemUpdate`, adding only when
  absent), `kSecAttrAccessibleAfterFirstUnlock` and never synchronizable, so they come
  back from an encrypted backup (ADR 0014, decision 17);
- the **App Store purchase sheet** and Apple's verdict on its transaction, which only a
  sandbox Apple Account and a server with the App Store provider can give (story 7);
- the **camera**, for the scanning half of pairing, and the **rendered QR code**, for the
  showing half.

Everything downstream of those is automated: the engine's steps in
`crates/futo-notes-sync/tests/hosted_scenarios/` (against the stub and, with
`HOSTED_STACK_API_URL` set, the server's own test stack in
`crates/futo-notes-sync/tests/hosted_stack.rs`), the
wizard model in Kotlin's `HostedSetupModelTest.kt` (the iOS model mirrors it), and the
Keychain slots in `KeychainVaultSecretStoreTests.swift`.

## Setup

The flow runs against the server's hosted test stack: `api`, `storage` (one per region)
and `mock-oidc` binaries plus Postgres and MinIO in Docker (futo-notes-server's "Hosted
test stack" doc). Build it host-only from a server checkout and give the stack its
own project, directory and ports, so it never collides with another session's. The
script paths below are the server repository's and the unpacked bundle's, not this one's:

<!-- check-agent-docs: ignore-next-block -->

```sh
git -C <futo-notes-server> worktree add /tmp/futo-server-qa <commit>
(cd /tmp/futo-server-qa && FUTO_RELEASE_HOST_ONLY=1 FUTO_RELEASE_DIR=/tmp/futo-server-qa-dist \
  scripts/build-release.sh qa)
cd /tmp/futo-server-qa-dist/hosted && tar xzf futo-notes-hosted-stack_qa.tar.gz
lsof -nP -iTCP:3325 -iTCP:3315 -iTCP:8392 -sTCP:LISTEN   # nothing may be listening
HOSTED_STACK_PROJECT=futo-qa HOSTED_STACK_DIR=/tmp/futo-qa-stack \
HOSTED_STACK_API_PORT=3325 HOSTED_STACK_STORAGE_PORT=3315 HOSTED_STACK_OIDC_PORT=8392 \
HOSTED_STACK_POSTGRES_PORT=15732 HOSTED_STACK_MINIO_PORT=19200 \
HOSTED_STACK_API_BIN=$PWD/futo-notes-api_qa_darwin_arm64 \
HOSTED_STACK_STORAGE_BIN=$PWD/futo-notes-storage_qa_darwin_arm64 \
HOSTED_STACK_MOCK_OIDC_BIN=$PWD/futo-notes-mock-oidc_qa_darwin_arm64 \
  futo-notes-hosted-stack/hosted-stack.sh up
```

The simulator shares the Mac's network stack, so `127.0.0.1` reaches every service with
no forwarding. Claim a simulator and launch a dev build pointed at the stack. The debug
override is the engine's own (`hosted_server()` honors `FUTO_HOSTED_SERVER` where
`debug_assertions` is on, and `just ios-native` builds the `dev` FFI profile); `simctl`
passes it through as `SIMCTL_CHILD_`, and only for the launch it is set on:

```sh
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer   # if xcode-select points at CLT
just qa-claim ios && export SIM=<from above>
SIMCTL_CHILD_FUTO_HOSTED_SERVER=http://127.0.0.1:3325 just ios-native
```

Keep `SIMCTL_CHILD_FUTO_HOSTED_SERVER` exported for every relaunch, `just puppet
relaunch` included; without it the app silently goes back to the baked address. The
sign-in screen names the address it will use: if it does not say `127.0.0.1:3325`, the
run proves nothing.

**Signing in without the sheet.** The auth sheet is OS UI that Puppet cannot reach. A
debug build has `DebugSignIn {sub}`, offered on the sign-in screen and while a sign-in
sheet is open: it begins a sign-in, walks the API → mock-oidc `/test/authorize?sub=` →
API callback hops itself, and completes with the redirect, exactly as the sheet would
hand it over. Every new `sub` is a new account. It does not exist in a release build.

**Billing.** iOS sells through the App Store only (Rust's `hosted_purchase_surface`), and
the App Store button stands only beside a product StoreKit loaded: launched with `simctl`
StoreKit asks the real sandbox, so the step says subscriptions aren't available. To buy,
run the app from Xcode, whose scheme loads `apps/ios/StoreKit/FutoNotes.storekit` (set
`FUTO_HOSTED_SERVER` in the scheme's environment), against a server that accepts Xcode's
test transactions (the server's dev-only StoreKit mode). Otherwise grant from a dashboard
session of the same `sub` with `POST /dev/billing/events/grant` (`lapse`, `expire`,
`refund` too); the app then reads it on **I've subscribed** (`CheckSubscription`).

Clean up: `hosted-stack.sh down` with the same variables, remove the server worktree and
`/tmp/futo-*` directories you made, and `just qa-release`.

## The story

### 1. A brand-new account reaches a running sync

1. **Sync** → "Sync with FUTO", **Log in with FUTO**, and the address line.
2. **Log in with FUTO** (`StartSignIn`). Expect the system consent alert — _"FutoNotesNative"
   Wants to Use "127.0.0.1" to Sign In_ — then the sheet. On a device, sign in; on a
   simulator, `DebugSignIn {"sub": "…"}`. The sheet goes away by itself, with no waiting
   row and nothing to poll.
3. **Choose where your notes are stored**, one row per region. Tapping one
   (`ChooseRegion {regionId}`) sends it at once; the step already says the choice is
   permanent.
4. **Subscribe to FUTO sync.** **Subscribe in the App Store** with its price, the renewal
   terms and **Restore Purchases**, on every storefront; no web checkout and no word of
   the website. **I've subscribed** re-reads.
5. **Choose a vault password**, **Create vault**, the recovery key once, the saved
   toggle, **Continue** → the account card: email, _Stored in <region>_, the
   subscription in words, the sync status, then Change vault password, New recovery key,
   Scan another device, Devices, Sign out, Delete account. **Manage subscription** only
   for an App Store subscription (Apple's sheet); a web one gets a line naming the
   website.

### 2. Another device, then this one again

6. On another device of the same account: **Unlock your vault** with three doors and no
   region or subscribe step. The vault password unlocks it; the note written here
   arrives.
7. Here: **Sign out** → sign in again → **Unlock**. **Scan from another device** →
   **Show a pairing code**; scan it from the other device; this one unlocks.

### 3. A lapsed subscription

8. Lapse the subscription. Write a note. Expect the status line _Sync paused_, and on
   the Sync screen the **Sync paused** banner with the App Store purchase. Notes from
   other devices still arrive.

### 4. Deleting, then restoring

9. **Delete account** → the confirmation → **Delete account** (`ConfirmDialog`). If the
   last sign-in is more than ten minutes old the sheet opens again for a fresh one
   (`reauthenticate=true` in the receipt's `opened`); finishing it runs the delete.
10. **This account is scheduled for deletion**, with when it becomes final, **Restore
    account** and Sign out. Sync stops and stays stopped: the server's log must not
    gain a 403 every few seconds.
11. **Restore account** → the account card and sync again.

### 5. Devices

12. **Devices** → every signed-in device, this one marked. Signing another one out
    (`RevokeDevice {device}`) removes it; that device's wizard is back at sign-in the
    next time its Sync screen loads. Signing this one out is Sign out.

### 5b. A revoked phone changes accounts

12a. From another device, sign this phone out (`RevokeDevice`). Here, the Sync screen is
     back at **Log in with FUTO**, with _This device still holds the key to a vault…_ and
     **Forget this vault…** under it.
12b. Sign in as a different test user: _This device's vault belongs to another FUTO
     account. Sign in with that account, or forget this vault first._ Nothing changes.
12c. **Forget this vault…** (`ForgetVault`) → _Forget this vault?_ → **Forget vault**
     (`ConfirmDialog`). The button goes away; the notes stay in the list. Signing in as
     the other user now reaches **Choose where your notes are stored**.

### 5c. Signing out reaches the browser (needs the server's `/account` pages and Clerk)

12d. On the account card, **Manage FUTO account** (`ManageFutoAccount`) opens the auth
     sheet on the account provider's own screen for this account; **Done** closes the sheet.
12e. **Sign out** → the confirmation names FUTO Notes and the FUTO account in your
     browser → **Sign out**. The wizard is back at **Log in with FUTO**, then the sheet
     opens on the sign-out page and closes itself. Closing it by hand changes nothing.
12f. **Log in with FUTO** asks for the email and password again rather than going straight
     through. The sign-in after that one goes straight through again.

Never run: the server pages ship with the Clerk move (2026-12-01).

### 6. Things only a phone can show

13. **The app killed during a token exchange.** Sign in, and terminate the app the
    moment the sheet closes. Relaunched, the wizard is either on the next step (the
    exchange landed) or back at **Log in with FUTO** with nothing half-kept. With a
    vault set up, kill it during a sync's first storage-token exchange: relaunched, sync
    resumes with no sign-in (the server answers a repeated rotation idempotently).
14. **The app killed while the sheet is open.** `ASWebAuthenticationSession` is in the
    app's process, so the sheet dies with it and nothing returns; the next **Log in with
    FUTO** replaces the abandoned sign-in.
15. **Dev and release side by side.** Install both (`com.futo.notes.dev` and
    `com.futo.notes`). Sign in on each. Each sheet returns to its own app — the schemes
    differ and neither is registered in `CFBundleURLTypes`, so no other app or page can
    open either.
16. **A restored backup.** Restore a phone from an encrypted backup of a set-up one,
    with the original phone wiped or put away. Every hosted item travels
    (`AfterFirstUnlock`, not `…ThisDeviceOnly`), so the restored phone opens straight onto
    the account card and syncs with no sign-in and no vault password.
17. **The trade-off: one backup on two phones.** Restore the same backup onto a *second*
    phone while the first is still in use. The two hold one refresh-token chain: the
    first to exchange spends the token the other holds, and the server's reuse detection
    (`refresh_token_reused`) signs **both** out. Expect each to land on **Log in with
    FUTO**, keep its notes, and sync again after signing in (the vault key is still
    held, so no vault password is asked). This is the decided cost of decision 17, not a
    bug.
18. **A dev install from before this change.** A dev build that ran M4 kept its items
    per notes root only, the rotating ones `…ThisDeviceOnly`. After upgrading the dev
    build (same `FUTO_HOSTED_SERVER`), the first Sync screen load adopts them onto this
    server's accounts as `AfterFirstUnlock` and removes the old ones: the account card
    appears with no sign-in. A release build never adopts them.

### 7. Buying in the App Store (needs a sandbox Apple Account and staging)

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
one not); and the staging server (`notes-staging.apps.futo.network`) configured with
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

## Last run — 2026-11-17 (branch `hosted-m4`, M4)

Simulator `futo-qa-1` (iPhone 17 Pro, Xcode 27), dev build with the `dev` FFI profile,
against a host-only build of futo-notes-server `6bd9131` on the ports above. Android
emulator `futo-qa-1` was the other device. Driven entirely with `FUTO_PUPPET_TARGET=ios
just puppet`.

- **1 — new account: PASS.** `StartSignIn` opened
  `…/api/auth/oidc/start?redirect_uri=tech.futo.notes.dev%3A%2Fsign-in&code_challenge=…&state=…`
  and the system consent alert appeared over the sheet (screenshot). `DebugSignIn
{"sub":"m4-user"}` → `screen "chooseRegion"` with US East, EU Central, Asia Pacific
  Southeast. `ChooseRegion eu-central` → the confirmation → `ConfirmDialog` → Subscribe.
  The simulator's storefront read as the US, so **Subscribe** was offered; it opened
  `…/dev/billing/checkout?customer=…`, a `POST` of that URL answered 200, and the wizard
  moved to **Choose a vault password** on its own. `CreateVault` → the key
  (`2E93-30HQ-G8JE-AQAN-NV84-5N2N-E80Z`) → account card *m4-user@example.test · Stored in
  EU Central · Active · Sync complete*, live.
- **Write and sync: PASS.** A note written here reached the server (3 objects for
  `m4-user` in `eu-central`) and the Android emulator (`file Untitled` → _Written on iOS
  for M4 hosted QA_).
- **2 — pairing: PASS.** Signed out, `DebugSignIn` again → Unlock. `SelectUnlockMethod
anotherDevice`, `ShowPairingCode` → QR and _Time left on this code: 5:00_. The QR was
  decoded from a screenshot and fed to Android's `ScanPairingCode`; after Android's
  **Send**, this device reached the account card with sync complete.
- **3 — lapsed: PASS.** After `POST /dev/billing/events/lapse`, a new note gave
  `sync.status → "sync.hosted.banner.syncPaused.title"` and the banner with
  **Subscribe**; the card read _Expired_. Relaunched with `-FUTOLicenseStorefront FRA`
  and lapsed again: the banner read _Subscribe at 127.0.0.1 in your web browser…_, the
  card _Manage your subscription at 127.0.0.1…_, and `actions` offered neither
  `Subscribe` nor `ManageSubscription`.
- **4 — delete and restore: PASS** (the delete was made from Android). This device's
  session was gone afterwards (the server's delete signs the other devices out);
  `DebugSignIn` landed on `screen "pendingDeletion"` (_In 29 days…_). `RestoreAccount` →
  account card, `sync.connected false → true`.
- **5 — devices: PASS** (revoked from Android). Reopening Sync here showed **Log in with
  FUTO**. A different account (`m4-fra`) was then refused: _That is a different FUTO
  account from this vault's. Sign out first to switch accounts._

### Not proven by this run

- **13–16 were not run.** A simulator cannot be restored from a backup, cannot sign in
  to a real identity provider in the sheet, and a release build cannot be pointed at
  the test stack. Killing the app mid-exchange was not attempted on iOS (no Puppet-safe
  way to land a terminate inside a request). They need a real iPhone and staging.
- The sheet was only seen to open and show its consent alert; every redirect here came
  from `DebugSignIn`, not from the sheet catching `tech.futo.notes.dev`. A device run
  against staging is the only proof of the `.customScheme` callback.
- After its session was revoked elsewhere, this device's open live stream kept reporting
  `live: true` until the Sync screen re-read the account.
- StoreKit purchases are M5; the App Store button is not built yet.
