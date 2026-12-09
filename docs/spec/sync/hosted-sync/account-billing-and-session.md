### Account, billing and session

- **The account card reads the account and billing** (`GET /api/account`,
  `GET /api/billing`) and shows the email, the region, how much is stored, the
  subscription state in words ("Active", "Payment failed. In 4 days, sync
  pauses.", "Expired"), where it was bought, "Manage
  subscription", "Manage FUTO account", "New recovery
  key", Sign out and Delete account. The app writes no billing state. One bought in the App Store
  or on Play is managed in that store: the build that sells through it opens the
  store's own screen from "Manage subscription" (`AppStore.showManageSubscriptions`
  on iOS, Play's subscriptions page on Android `play`), and any other build says
  so in words instead of offering a button. A web subscription is managed in the web portal — a fresh
  one-shot URL minted per press and opened in the system browser — where Rust's
  `hosted_portal_surface` lets the build link to it (desktop, Android `direct`,
  iOS on the US storefront); elsewhere (Android `play`, iOS outside the US) the
  card names the website in plain text. The portal rule is its own, never the
  checkout flag (ADR 0014, decision 19).
  → `subscriptionState.ts` + HostedAccountCard.svelte _(desktop)_,
  SubscriptionState.swift + HostedAccountCardView.swift _(iOS)_,
  SubscriptionState.kt + HostedAccountCard.kt _(Android)_, `hosted/billing.rs`
  `hosted_portal_surface`
  > **Gap:** the iOS and Android cards show no usage yet.
- **A store subscription is bought in the store, and the app finishes or
  acknowledges nothing the server has not taken** _(iOS, Android `play`)_. One
  auto-renewable monthly subscription, `com.futo.notes.sync.monthly` in both
  stores (Rust's `HOSTED_SUBSCRIPTION_PRODUCT_ID`), in its own App Store
  subscription group and Play subscription, apart from the license; Family
  Sharing is off. The purchase names the account with the billing's
  `store_account_token` (StoreKit's `appAccountToken`, Play's
  `obfuscatedAccountId`) and hands the server the transaction's
  `jwsRepresentation` or the purchase token. StoreKit's `finish()` runs only
  after the server answered 2xx, so a crash, a lost network or a refusal leaves
  the transaction to StoreKit, which hands it to the launch listener again; Play
  is never acknowledged by the app (the server does it), and every start hands
  the server everything the Google account holds. A pending payment (Ask to Buy,
  a payment that has not cleared) submits nothing and says it is waiting.
  Restore Purchases _(iOS)_ syncs the App Store and resubmits the account's
  current entitlement; "I've subscribed" does the same with Play _(Android
  `play`)_. A subscription bound to another FUTO account (`409
  store_subscription_owned_elsewhere`) says it belongs to another FUTO account,
  never which, and is never moved. → AppStoreHostedPurchase.swift +
  StoreKitHostedAppStore.swift + HostedStoreOfferView.swift _(iOS)_,
  `app/src/play/…/PlayHostedPurchase.kt` + LivePlayBilling.kt +
  HostedSubscribeStep.kt _(Android)_; AppStoreHostedPurchaseTests,
  HostedAppStoreStoreKitTests, PlayHostedPurchaseTest,
  HostedStorePurchaseModelTest
  > **Gap:** no purchase has reached a real App Store or Play verifier yet; the
  > sandbox and license-tester stories are in `docs/qa/hosted-sync-ios-app-store.md`
  > and `docs/qa/hosted-sync-android.md`.
- **The App Store purchase stands with its disclosures** _(iOS)_ (Guideline
  3.1.2): the price and period as the App Store localizes them, how it renews
  and how to cancel, the Privacy Policy and Terms of Use, and Restore
  Purchases, on the subscribe step and on the Sync paused banner. On the US
  storefront the web checkout stands beside it with equal weight (ADR 0009);
  anywhere else there is no web button and no word of the web (ADR 0005).
  Android `play` shows Play's formatted price and the renewal terms beside its
  button. → HostedStoreOfferView.swift, HostedSubscribeStep.kt
  The Privacy Policy link is `https://docs.futo.cloud/legal/privacy`; Terms of Use is
  Apple's standard EULA. → HostedStoreOfferView.swift
- **A refused write is a banner, not an error, and only a refused write raises
  it.** Once a write is refused for want of a subscription (`402
  subscription_required`, or storage refusing a read-only token), the sync
  screen shows **Sync paused** with a way to subscribe (the store's purchase
  where the build sells through one, else the web checkout where it may link)
  and says that notes from other devices still arrive. Nothing says so before: a lapsed account with a
  vault unlocks and reads first (ADR 0014, decision 3). Reads are never gated,
  and there is no storage quota, so nothing is ever "full". → `hostedBanner.ts`
  _(desktop)_, HostedSetupModel.swift _(iOS)_, HostedSetupModel.kt _(Android)_;
  `tests/cross-platform-sync.mjs` (`hosted lapsed subscription pauses writes and
  keeps reads`) proves the banner, its absence before the refused write, the read
  still arriving and the held-back write going up after Subscribe, on the real
  desktop app
- **The refused cycle raises the banner itself, before anyone opens the account
  screen.** The engine reports a `402` on the write half of a cycle as
  one named verdict on that cycle, decided once in Rust, and each shell keeps the
  newest one, so the banner is up the moment the refused cycle ends rather than
  on the next billing read. It is never a latch: the first cycle that is not
  refused clears it, which is how subscribing makes the banner go away with
  nothing reset. → `futo_notes_sync::WriteRefusal` + `SyncSummary.write_refusal`
  (`sync/outcome.rs`), projected as `writeRefusal` through both shell
  contracts; `hostedWriteRefusal.svelte.ts` _(desktop)_,
  `SyncManager.lastWriteRefusal` _(iOS, Android)_
- **Sync paused shows wherever the person is** _(desktop)_. The sync indicator
  in the window's corner becomes a pause button ("Sync paused. Subscribe to sync
  again.") that outranks every other sync state, and pressing it opens Settings
  at Sync, where the banner and Subscribe are. → SyncStatusBar.svelte,
  NotesShell.svelte, SettingsScreen.svelte `initialSection`
- **A refused write says what actually happened on the sync status line.** It
  reads "Sync paused" with the explanation, not "Sync completed with errors" —
  nothing is broken, the account simply may not write, and the generic wording
  sent people looking for a server fault. → `syncManager.svelte.ts`
  `syncErrorForSource` _(desktop)_, `SyncManager.applyOutcome` _(iOS, Android)_,
  `sync.errors.writePausedSubscription`
- **Deleting the account schedules it, after asking, and needs a recent
  sign-in.** The confirmation says the account and the notes stored
  with FUTO go in 30 days, that other devices are signed out now, that the notes
  on this device stay, and that an App Store subscription is cancelled in the
  App Store. A session that signed in more than ten minutes ago is sent through
  the browser again with the provider asked for credentials
  (`reauthenticate=true`); the new session replaces this device's, sync is
  handed it at once, and the deletion is sent again. Abandoning that sign-in
  deletes nothing. → `createHostedSyncSettings.svelte.ts` `deleteAccount`,
  `hosted/account.rs` `delete_account`; `tests/cross-platform-sync.mjs`
  (`hosted pending deletion then restore`)
- **A pending deletion is its own screen, with the purge date and Restore.**
  Sync stops (every sync route answers `403
  account_pending_deletion`) and the notes on this device stay. Restore cancels
  the deletion and sync starts again; past the grace period it says the account
  can no longer be restored. → PendingDeletionStep.svelte, `hosted/account.rs`
  `restore_account`
- **A refusal only the person can end stops background sync until they act.**
  An account pending deletion, a session signed out from another device, and an
  account with no region are refused on every cycle, and the server ends the
  event stream the moment the first two happen. The live loop stops on them, and
  _(desktop)_ so does the poll: nothing more reaches the server until a cycle
  the person starts (Sync now, Restore, signing in again) gets through. The
  status line says which: scheduled for deletion, or log in with FUTO again. →
  `session/live/connected_stream.rs` `classify_cycle_error`, `autoSync.ts`,
  `syncErrorClassification.ts` `syncStopReason`
- **Signed out elsewhere, signing back in syncs again.** When the Sync screen
  finds this device signed out by another one (revoked, or the account deleted
  there), the session it was running is ended, so signing in again to the same
  account starts a fresh one rather than leaving the account card on "Not
  connected" until a relaunch. → `createHostedSyncSettings.svelte.ts`
  _(desktop)_, `HostedSetupModel` `sessionEndedEffect` _(iOS, Android)_;
  `HostedSetupModelTest.kt`
- **Devices & access is the account's one list of signed-in sessions, and can
  sign any removable one out.** The account card shows "Pair a device or agent"
  and "Devices & access" (agent-pairing.md) in place of a separate devices list.
  Each device row is the name the device signed in with, or its User-Agent when
  it gave none, with "This device" or when it was last used.
  Every platform's name carries its OS: "giantmac (macOS)", "iPhone (iOS)",
  "Pixel 9 (Android)". Revoking asks first _(desktop)_; revoking this device
  signs it out exactly as Sign out does. → `ServerAccessGroups.svelte`, `hosted/account.rs` `revoke_session`;
  `tests/cross-platform-sync.mjs` (`hosted revoking a device signs it out`)
- **Issuing a new recovery key asks for no current secret, only a yes.** This
  device already holds the vault key, and a device set up by scanning a QR code
  never saw a recovery key, so requiring one would lock that device out. The
  account card asks "Replace your recovery key?" first. The new key appears on
  the wizard's own save screen, and the old one stops working the moment it
  does. There is no vault password to change, so the card has no such button.
  → `hosted/vault/rewrap.rs` `new_recovery_key`, `e2ee_hosted_new_recovery_key`;
  `tests/hosted_scenarios/new_recovery_key.rs`
  (`a_new_recovery_key_invalidates_the_old_one`)
- **A new recovery key rewraps the vault key and replaces the stored material.**
  A `PUT` of key material replaces the whole of it, so the engine sends the one
  wrapping it now keeps (server ADR 0006, rule 2). It does not change the vault
  key itself, which is why notes already stored stay readable. A key shown but
  not yet confirmed is written to the OS secret store before the `PUT`, so a
  crash between the two loses nothing. A refused write removes it again; a
  network failure keeps it, because the outcome is unknown.
  → `hosted/vault/rewrap.rs`, `hosted/vault/pending.rs`
- **A rewrap is guarded by the revision the person was looking at.** The engine
  remembers the `key_updated_at` of the key material it last read and sends it as
  `previous_key_updated_at`; a server that has moved on answers `409` with the
  authoritative material. That surfaces as `vaultKeyChangedElsewhere` — "your
  vault's key was changed on another device, try again" — and nothing is
  overwritten. The engine adopts what the refusal carried, so the person's own
  second press lands with no re-read to ask for. Re-reading at the moment of the
  write instead would quietly overwrite the other device's change.
  → `server/account.rs` `rewrap_key`, `hosted/vault/rewrap.rs` `rewrap`;
  `tests/hosted_scenarios/new_recovery_key.rs`
  (`a_stale_recovery_key_revision_is_refused`,
  `a_pending_key_replaced_elsewhere_is_dropped`)
- **A device that does not hold the vault key cannot issue a new recovery key**,
  and is told so (`vaultLocked`) rather than shown a screen that cannot work.
  → `tests/hosted_scenarios/new_recovery_key.rs`
  (`a_locked_device_cannot_issue_a_new_recovery_key`)
- **A new recovery key on one device reaches no other device.** The vault key is
  unchanged, so every other device keeps the key it already holds, stays on the
  account card rather than being sent back to a wizard, and keeps syncing — it
  is never told anything happened. → `tests/hosted_scenarios/new_recovery_key.rs`
  (`a_new_recovery_key_leaves_another_device_untouched`,
  `a_new_recovery_key_leaves_another_device_syncing`, which run against the
  hosted test stack (`hosted_stack.rs`) as well as the in-test stub)
- **Sign out is one action**: it revokes the session on the server (best
  effort), deletes every hosted secret from the OS secret store — the vault key,
  the session and storage refresh tokens, the region, the vault's account and any
  sign-in in progress — and demotes this vault's sync state exactly as disconnect
  does; desktop clears the shown "last synced" time on both paths, through the
  same `clearLastSyncedAt` call, and stops listening for a browser. It asks for
  confirmation first. The notes on disk are untouched. There is no
  locked-but-signed-in halfway state. → `hosted/vault/session.rs` `sign_out`,
  `syncServiceE2ee.ts` `disconnectE2ee` / `forgetHostedE2ee`
- **Sign out also signs the browser out of the FUTO account.** The account
  provider (Clerk) has no logout endpoint, so once this device is signed out the
  app opens the server's `/account/sign-out` page in the browser it signs in with
  — the iOS auth sheet (shared web session) and the Android Custom Tab, which the
  page hands back on `tech.futo.notes[.dev]:/return` so the sheet closes or the
  tab pops; the system browser on desktop, where the page simply says it is done.
  It is best-effort: no browser, or closing it, leaves this device as signed out.
  The confirmation says both ("Sign out of FUTO Notes on this device, and of your
  FUTO account in your browser?"). → `hosted/pages.rs` `signed_out_page`,
  `createHostedSyncSettings.svelte.ts` `signOut` _(desktop)_,
  `HostedSetupModel.signOut` _(iOS, Android)_; `HostedSetupAccountTest.kt`,
  `createHostedSyncSettings.test.ts`
  > **Gap:** not yet run against the server's real page or Clerk on any
  > platform.
- **The sign-in after a sign-out asks for credentials.** Signing out, "Forget
  this vault" and revoking this device leave one flag in the secret store; the
  next sign-in sends `prompt=login`, and only a completed sign-in clears the flag.
  → `hosted/sign_in.rs` `begin_sign_in`; `tests/hosted_scenarios/wizard_lifecycle.rs`
  (`the_sign_in_after_signing_out_asks_for_credentials`)
- **"Manage FUTO account" opens the account provider's own account screen** in
  the sign-in browser: the server's `/account?sub=` page, for the `sub` that
  `GET /api/account` names, with the same return address on the phones for its
  Done button. → `hosted/pages.rs` `account_page`, `e2ee_hosted_account_page`
  _(desktop)_, `HostedSetupModel.manageFutoAccount` _(iOS, Android)_, Puppet
  `ManageFutoAccount`
- **"Forget this vault" lets a revoked device change accounts.** A device
  signed out from another one keeps its vault key and the account that key
  belongs to, so a sign-in to any other account is refused ("This device's vault
  belongs to another FUTO account…"). Whenever this device still holds any of
  the key, that account, a session or a refresh token, the sign-in screen
  offers **Forget this vault…**, after a confirmation that says the notes stay.
  It is one Rust sequence, the same as sign out: revoke whatever session is
  still held (best effort), forget every hosted secret for this vault and
  server — the key before the account that pins it, so a refused delete never
  leaves an ownerless key — and demote its sync state. A slot the store cannot
  read counts as held, so the offer never hides. The notes on disk are untouched, and the
  device can then sign in to any account. → `hosted/vault/session.rs`
  `holds_vault` / `forget_vault`, `e2ee_hosted_forget_vault` _(desktop)_,
  `HostedSetupClient.forgetVault` _(iOS, Android)_, Puppet `ForgetVault`;
  `tests/hosted_scenarios/account_lifecycle.rs`
  (`a_revoked_device_forgets_its_vault_and_signs_in_to_another_account`)
- **An expired hosted session is a trip to the browser, never a vault reset.**
  `invalid_session` surfaces as "log in again"; the vault key, the object map,
  the pull cursor, and every note stay exactly where they are. → `hosted/mod.rs`
  `HostedError::SignInAgain`, `hostedSyncErrors.ts` _(desktop)_,
  HostedSyncErrors.swift _(iOS)_, HostedSyncErrors.kt _(Android)_
- **The device keeps its hosted secrets in the OS secret store, keyed per
  hosted server and notes root. There is no vault password to store.** They are the 32-byte vault key and
  the FUTO account it belongs to, a recovery key issued but not yet confirmed saved (an opaque string in
  the same class of storage as the vault key; Rust deletes it on confirmation and on
  forgetting everything), the session token, the rotating storage refresh
  token and its region's address, and, while the browser is open, the sign-in in
  progress — and, not a secret, whether the next sign-in must ask for
  credentials. A device set up by scanning a code and one set up by recovery key are
  indistinguishable afterwards.
  Every platform names each one `<slot>|<server>|<root>`, so a setup pointed at
  any other server finds nothing to send there; the phones take the server from
  Rust (`hosted_server_url`). Each is written by overwriting in place and
  never by a delete then an add, so a crash between the two cannot lose a
  freshly rotated refresh token; the hosted session token has an entry of its
  own, apart from the self-hosted one the webview reads. **No session or refresh
  token reaches the webview**, in a debug build either: commands answer who is
  signed in and how a step ended, never a token. On iOS that store is the
  Keychain, under the same config-separated service the sync password uses, so a
  debug build can never read the production vault's key. Every hosted item is
  `kSecAttrAccessibleAfterFirstUnlock`, never `…ThisDeviceOnly` and never
  synchronized, so a phone restored from an encrypted backup comes back with a
  consistent set — key, account and both tokens (ADR 0014, decision 17). The
  trade-off: restoring that backup onto a second phone while the first is in
  use puts one refresh-token chain on both, and the server's reuse detection
  signs both out; each signs in again and nothing is lost. In a debug build,
  items an earlier dev build kept per notes root only, some `…ThisDeviceOnly`,
  are moved onto the current server's accounts with the new accessibility on
  first use — all or nothing, never merged into a set already there; a release
  build leaves such items unread.
  > **Gap:** release-config internal builds (TestFlight, Android prereleases)
  > left per-vault hosted items from the earlier hosted design; nothing removes
  > them yet. On Android it is the
  Keystore-backed `SecureStore`, whose AES-256/GCM key never leaves the Keystore
  and whose prefs live under the build's own application id, so a debug build
  cannot read the production vault's key either; a write that the Keystore does
  not keep is an error rather than a device that looks set up. On desktop it is
  the OS keyring, or, on a Linux desktop with no Secret Service at all, the same
  unencrypted app-data file the self-hosted password falls back to (see "all
  three shells persist the sync password" in live-sync.md). →
  `password_store/` `KeyringVaultSecrets` _(desktop)_, Keychain.swift +
  KeychainVaultSecretStore.swift _(iOS)_, SecureStore.kt +
  KeystoreVaultSecretStore.kt _(Android)_
- **An address that does not offer hosted sign-in says so** rather than opening a
  browser onto a route that is not there. The capability document is probed
  before the first sign-in begins. → `e2ee_hosted_probe`
