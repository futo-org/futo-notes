# Log in with FUTO, on Android

## Why a person, not a test

Five things in this flow only exist on a device:

- the **Chrome Custom Tab** that sign-in, checkout and the portal open in, and the way
  a sign-in comes back: the browser opens this build's redirect scheme
  (`tech.futo.notes` in release builds, `tech.futo.notes.dev` in every debug variant),
  `HostedSignInRedirectActivity` pops the tab and hands the URL to `MainActivity`
  **before** it resumes, so the return is never read as the person closing the tab;
- the **process dying while the browser is in front**, which Rust survives because the
  sign-in in progress is in the Keystore-backed store before the tab opens;
- the **Keystore-backed `SecureStore`**: the vault key, the session token, the rotating
  storage refresh token, the sign-in in progress, the vault's account and a recovery key
  not yet confirmed saved, every write a `commit()` that raises when it did not reach
  disk;
- the **flavor**: `direct` links to the web checkout and portal, `play` never does and
  always sells through Play Billing (Rust's `hosted_purchase_surface`, ADR 0005 and
  0007), whose sheet and Google's verdict need a license tester and a server with the
  Play provider (story 7);
- the **camera** and the **rendered QR code**, for pairing.

Everything downstream is automated: the engine in
`crates/futo-notes-sync/tests/hosted_scenarios/`, the wizard model in
`HostedSetupModelTest.kt`, intent routing in `IntentRouteTest.kt` and
`SignInRedirectGateTest.kt`, and the flavor's distribution in `HostedSyncBuildTest.kt`,
all under both flavors in `just test-android-native`.

## Setup

Run the server's hosted test stack exactly as the iOS story does (host-only build, its
own `HOSTED_STACK_PROJECT`, directory and ports; check them with `lsof` first). The
emulator reaches the Mac's loopback only through `adb reverse`, and the sign-in walks
through the API, mock-oidc and back, so all of the API, the three storage regions and
mock-oidc need it — and the app must use `127.0.0.1`, not `10.0.2.2`, because the
redirects name `127.0.0.1`:

```sh
just qa-claim android && export ANDROID_SERIAL=<from above>
for p in 3325 3315 3316 3317 8392; do adb reverse tcp:$p tcp:$p; done
FUTO_HOSTED_SERVER=http://127.0.0.1:3325 just android-native
```

`just android-native` with `FUTO_HOSTED_SERVER` set builds the `dev` FFI profile (the
engine honors the override only where `debug_assertions` is on) and launches with the
`futo_hosted_server` extra (`DebugHostedServer`). A later launch needs the extra again:
`adb shell am start -n com.futo.notes.dev/com.futo.notes.MainActivity --es
futo_hosted_server http://127.0.0.1:3325`. The sign-in screen names the address. The
`play` flavor is `FUTO_ANDROID_FLAVOR=play` on the same command.

**Signing in without the tab.** A debug build has `DebugSignIn {sub}`, offered on the
sign-in screen and while a sign-in tab is open: it walks API → mock-oidc
`/test/authorize?sub=` → API callback itself and completes with the redirect. The
release source set's sibling refuses, and the verb is not offered there.

**Proving the real redirect path.** To exercise the intent filter, trampoline and
routing rather than the debug verb, start a sign-in, walk its URL (the receipt's
`opened`) through `/test/authorize` with `curl` and a cookie jar, and hand the final
`Location` to the OS the way the browser would:

```sh
adb shell am start -a android.intent.action.VIEW -c android.intent.category.BROWSABLE \
  -d "'tech.futo.notes.dev:/sign-in?code=…&state=…'"
```

**Billing.** As on iOS: `Subscribe` (direct) opens the mock checkout, and a `POST` of
its URL completes it; `POST /dev/billing/events/{grant,lapse,expire,refund}` from a
dashboard session of the same `sub` moves the subscription.

Clean up: `adb reverse --remove` each port you added, stop the stack, `just qa-release`.

## The story

### 1. A brand-new account reaches a running sync

1. Settings → **Sync** → "Sync with FUTO", **Log in with FUTO**, the address line.
2. **Log in with FUTO** (`StartSignIn`): a Custom Tab. Finish signing in. The tab goes
   away and the app moves on by itself, with no Back and no waiting row.
3. **Choose where your notes are stored**; tapping a row sends it at once (the step
   already says the choice is permanent).
4. **Subscribe**: on `direct`, the button opens checkout in a tab; on `play` (until M5's
   Play Billing), the website is named in plain text with **I've subscribed**.
5. **Create your vault**: no field, one **Create vault** button (`CreateVault`).
   **Save your recovery key**: the key in 14 groups of 4, **Copy**, **Share**, the
   warning, and **Continue** disabled until **I've saved my recovery key** is ticked
   (`SetRecoveryKeySaved`). System Back does nothing and the Sync screen has no back
   arrow; "Use my own server" is not offered.
5a. **Killed before Continue.** Kill the app on that screen (`adb shell am force-stop
    com.futo.notes.dev`) and launch it again with the `futo_hosted_server` extra. It
    opens on the Sync screen by itself, on the same key, unticked.
5b. Tick, **Continue** (`ContinueRecoveryKey`) → the account card: email, _Stored in
    <region>_, subscription, sync status, New recovery key, Scan another device, Manage
    subscription (only where the portal may be linked), Devices, Sign out, Delete
    account. No Change vault password. A note written now syncs. Relaunching no longer
    opens Sync.
5c. **New recovery key** (`ReplaceRecoveryKey`) asks first (**Replace key**,
    `ConfirmDialog`), then shows the save screen with _Your old recovery key stopped
    working the moment this one appeared._

### 2. The other doors

6. On an account that already has a vault (or after **Forget this vault…** and signing
   in again): **Unlock your vault** with no region or subscribe step, two doors, **Scan
   from another device** selected and no code shown until its button is pressed. The
   recovery key (lower case, no dashes) and **Scan from another device** each unlock it,
   and neither shows a recovery key to save. A vault from an earlier test version with no
   recovery key shows only the scan door and says why (`sync.hosted.unlock.noRecoveryKey`).
7. **Scan another device** from the card reads another device's code, names it, and
   **Send** unlocks it. With no camera, or the camera refused, the screen says to type
   the recovery key on the other device, or issue a new one here first.

### 3. A lapsed subscription

8. Lapse it; write a note. _Sync paused_ in the status, and the **Sync paused** banner on
   the Sync screen: **Subscribe** on `direct`, the website named on `play`.

### 4. Deleting, then restoring

9. **Delete account** → confirm. A sign-in older than ten minutes opens the tab again
   with `reauthenticate=true`; its redirect runs the delete.
10. **This account is scheduled for deletion**: when it becomes final, **Restore
    account**, Sign out. Sync stops; the server's log gains no repeated 403s.
11. **Restore account** → the card, syncing.

### 5. Devices

12. **Devices** lists every session, this one marked. **Sign out** on another removes
    it; on this one it is Sign out.

### 5b. A revoked phone changes accounts

12a. From another device, sign this phone out. Here, the Sync screen is back at **Log in
     with FUTO**, with **Forget this vault…** under the address line.
12b. Signing in as a different test user is refused: _This device's vault belongs to
     another FUTO account. Sign in with that account, or forget this vault first._
12c. **Forget this vault…** (`ForgetVault`) → **Forget vault** (`ConfirmDialog`). The
     button goes away and the notes stay; the other user's sign-in now reaches the region
     step. On `play`, Manage subscription on a web subscription is plain text naming the
     website (Rust's `hosted_portal_surface`); on `direct` it opens the portal.

### 5c. Signing out reaches the browser (needs the server's `/account` pages and Clerk)

12d. **Manage FUTO account** (`ManageFutoAccount`) opens a Custom Tab on the account
     provider's own screen for this account; **Done** pops the tab back to the app, which
     shows no error and starts no sign-in.
12e. **Sign out** → confirm. The wizard is back at **Log in with FUTO**, then a Custom
     Tab opens on the sign-out page and pops itself. Chrome may refuse a script's
     navigation to the app's scheme without a tap; if the tab stays, closing it changes
     nothing here.
12f. **Log in with FUTO** asks for the email and password again; the sign-in after that
     one goes straight through.

Never run: the server pages ship with the Clerk move (2026-12-01).

### 6. Things only a phone can show

13. **The process dies while the browser is open.** Start a sign-in, let the system kill
    the app (or `adb shell run-as com.futo.notes.dev kill -9 <pid>` on a debug build),
    then finish in the browser. A fresh process starts on the Sync screen and completes
    the sign-in.
14. **The app is killed during a token exchange.** Kill it the moment the redirect
    lands. Relaunched, it is on **Log in with FUTO** or on the next step, never half
    signed in; a second sign-in works. With a vault, kill it during a sync's first
    storage-token exchange: relaunched, sync resumes without a sign-in.
15. **Dev and release side by side.** Install a release build next to the dev one. Each
    sign-in returns to the app that started it. (The perf variant, `.perf.dev`, claims
    the dev scheme too; a redirect landing in the wrong one is refused by its state.)
16. **A recreated activity** (rotate a foldable, change font size) after a sign-in does
    not sign in again or show an error: the redirect it was started with is spent.

### 7. Buying on Google Play (needs a license tester and staging)

The local test stack has no Play provider (`rails.play` is false, so the button never
shows), and an emulator without a Play-signed-in Google account cannot buy. What a JVM can
prove is automated under the `play` flavor: `PlayHostedPurchaseTest` (the rules, over a
fake `BillingClient`: the purchase names the account, its token goes to the server, a
pending payment submits nothing, nothing is acknowledged here, and start and Restore
hand everything held to the server again) and `HostedStorePurchaseModelTest` (what the
step shows for each outcome). `DirectHasNoPlayBillingTest` proves `direct` carries no
Play Billing, with `PlayCarriesPlayBillingTest` as its control. Everything below needs
the real thing.

**Needs:** a `play` build from an internal-testing track (Play Billing refuses
side-loaded builds, so `just deploy-android play` is not enough on its own); the
subscription `com.futo.notes.sync.monthly` with a one-month auto-renewing base plan at
$5.75 in Play Console, for `com.futo.notes` (and for `com.futo.notes.dev` only if that
is a Play app too); a Google account added as a **license tester** and signed in to the
device's Play Store; and the staging server configured with the Play provider (package
name, service account, the product id) and real-time developer notifications on Pub/Sub
pointed at it. Test subscriptions renew every 5 minutes.

17. **A new account.** On `play`, sign in as a new staging account and choose a region.
    The subscribe step shows **Subscribe on Google Play**, Play's price _$5.75 a month_
    and the renewal terms, and no website. Buy with the tester's test card
    (`SubscribeInStore`). Expect: the wizard moves to **Create your vault**; on the
    server the entitlement is `play`, `sandbox`, bound to this account and
    **acknowledged by the server** — Play Console shows it acknowledged, and it is not
    refunded after three days (5 minutes on a test track).
18. **Killed between the purchase and the submit.** Kill the app the moment Play's
    sheet confirms. Relaunch: on start the app hands the held purchase to the server
    (`queryPurchasesAsync`), the account is entitled, and the wizard is past the step.
19. **A pending payment.** Buy with the test card "Slow test card, approves after a few
    minutes". Expect: _Your purchase is waiting for approval…_, nothing submitted;
    when it clears, Play reports it, it is submitted, and the open Sync screen moves on.
20. **The subscription belongs to another FUTO account.** Sign in as a second staging
    account on the same Google account and tap **I've subscribed**. Expect: _This store
    subscription belongs to another FUTO account. Sign in with that account to use it._
    — no account named, nothing moved. Tapping **Subscribe on Google Play** gets Play's
    "already subscribed", which hands the same purchase over and says the same.
21. **Manage, renewal and lapse.** With a Play subscription, **Manage subscription**
    opens Play's subscriptions page at this subscription. Cancel there and wait out the
    period: renewals keep `expires_at` moving with the app closed (RTDN), and after the
    lapse the next write raises **Sync paused**, whose Play button buys again.
22. **`direct` never offers Play.** On `direct` the same account sees only the web
    checkout; a Play-bought subscription is described in words, with no button.

**Still open after this story:** Play's review of the subscription offer, and refund
handling (a voided purchase → the account lapses) on a real refund.

## Last run — 2026-11-17 (branch `hosted-m4`, M4)

Emulator `futo-qa-1` (`sdk_gphone64_arm64`, API 36), `directDebug`, `dev` FFI profile,
against a host-only build of futo-notes-server `6bd9131` on 3325/3315–3317/8392 over
`adb reverse`. The iOS simulator was the other device. Driven with
`FUTO_PUPPET_TARGET=android just puppet`; redirects delivered as above.

- **Real redirect path: PASS.** `StartSignIn` → the tab, with
  `pending_sign_in_{iv,ct}` written before it opened. The redirect handed to the OS went
  through `HostedSignInRedirectActivity` (dumpsys: `MainActivity` back on top, the tab
  popped) and the wizard landed on **Unlock your vault** (the account had a region and a
  vault from iOS). The first attempt exposed a bug — the effect that took the redirect
  was keyed on `busy`, so starting the exchange cancelled it — fixed before the rest.
- **Unlock by vault password: PASS.** `session_token`, `storage_refresh_token`,
  `vault_account` and `vault_key` written; `vault +note "Untitled"`, whose content was
  _Written on iOS for M4 hosted QA_. The card read *m4-user@example.test · Stored in EU
  Central · Active · Sync complete* with Manage subscription (`direct`, web subscriber).
- **Pairing, scanning side: PASS.** `ScanPairingCode` with the code iOS showed →
  _Give this device access to your notes?_ naming `futo-qa-1` → `ConfirmDialog`; iOS
  unlocked.
- **Recovery key: PASS.** `2e9330hqg8jeaqannv845n2ne80z` (lower case, no dashes)
  unlocked.
- **Lapsed: PASS.** After the lapse, creating a note gave `sync.lastError … (HTTP 402)`
  and `sync.status → "sync.hosted.banner.syncPaused.title"`; the Sync screen showed the
  banner with **Subscribe** and the card _Expired · Sync paused_.
- **Delete with re-auth, then restore: PASS, twice.** `DeleteAccount` + `ConfirmDialog`
  opened `…&reauthenticate=true`; finishing it (once by the real redirect, once by
  `DebugSignIn`) landed on _This account is scheduled for deletion … In 29 days_. The
  API log's 403 count did not move over 30 s. Restore (from iOS once, here once) →
  `sync.status → "sync.status.complete"`.
- **Devices: PASS.** The list showed `futo-qa-1`, this device, and a curl
  dashboard session (user agent curl/8.7.1); `RevokeDevice futo-qa-1` removed it, and `RevokeDevice
sdk_gphone64_arm64` (this one) → `screen "SIGN_IN"`, `sync.connected true → false`,
  notes kept.
- **13, process death: PASS.** With the tab open, `kill -9` of the app's process (task
  kept: `MainActivity` under Chrome); the redirect then started pid 4398 and the wizard
  finished the sign-in on **Unlock**.
- **14, killed during the exchange: PASS (as far as an emulator shows).** Killed 150 ms
  after the redirect was delivered; the API saw no `/api/auth/oidc/token` for it and no
  session was created. Relaunched: **Log in with FUTO**, no error; the next sign-in
  worked.

### Not proven by this run

- **15 and 16 were not run.** No release-signed build was installed (it cannot be
  pointed at the test stack), and no configuration change was forced. 16 is covered by
  `SignInRedirectGateTest`.
- 14's storage-token half (killing during a rotation) was not run: landing a kill inside
  that request is not repeatable on an emulator. The engine's lost-response retry is
  covered by `hosted_scenarios`.
- A person's own sign-in in the Custom Tab against a real identity provider, and a
  return when Android blocks the background activity start, need a real phone and
  staging.
- `play`: built and unit-tested (both flavors), not installed. Play Billing is M5.
- The emulator's `qa-claim` reported _software-keyboard setting did not persist_; a
  re-claim fixed it. Nothing here needed the keyboard.
