### Sign-in wizard, vault password and recovery key

- **The sync screen leads with "Log in with FUTO"; "Use my own server"
  discloses today's URL and password fields, unchanged.** The disclosed panel is
  literally the same `SyncSettingsSection` _(desktop)_ /
  `SelfHostedSyncSections` _(iOS, Android)_ the flag-off build renders, not a
  second copy of it, so self-hosting cannot drift from it. The offer disappears
  once hosted sync is set up. On iOS this is the Sync sheet reached from
  Settings → Sync, and on Android the Sync screen reached the same way; "Use my
  own server" is a disclosure row on both. →
  HostedSyncSettingsSection.svelte _(desktop)_, HostedSyncSections.swift +
  SyncView.swift _(iOS)_, HostedSyncSections.kt + SyncScreen.kt _(Android)_
- **Which step the wizard is on is computed from server facts, never
  remembered.** Rust's `current_step` reads the account (`GET /api/account`):
  whether there is a session and whether a deletion is pending, choosing a region
  first if the account has none; then whether the vault has key material and whether this device holds
  the vault key; and — only when there is no vault — whether the account may
  write. Quitting halfway and reopening therefore lands on the right screen by
  construction; no shell keeps a wizard position, and none may start. → `hosted/vault.rs`
  `current_step`, `createHostedSyncSettings.svelte.ts`; guarded by "the step is
  read from the state machine, never remembered here" in `HostedSetupModelTest.kt`
  (Android), the surviving reference shell suite for the hosted wizard
  > **Gap:** iOS and Android have no screen for `pendingDeletion` yet and show
  > the account card for it (plan M6).
- **Two shapes, plus a lapse.** No vault yet: sign in → subscribe → choose a vault password → save the recovery key → sync. Vault
  exists: sign in → unlock → sync, with no region or subscribe step. Subscribe
  cannot be skipped in the first shape because writing the vault key is
  entitlement-gated. A lapsed account that has a vault unlocks and reads like
  any other; it hears about the subscription when a write is refused (Account,
  billing and session). → `tests/cross-platform-sync.mjs` (`hosted no vault
  shape reaches a first sync`, `hosted vault exists unlocks by vault password`,
  `hosted vault exists unlocks by recovery key`), which drive the real desktop
  app against futo-notes-server's hosted test stack
- **A deployment that limits sign-ups says so.** When the API admits new
  accounts only from approved email domains (`ALLOWED_EMAIL_DOMAINS`), a sign-in
  that would make a new account comes back with `error=signup_not_allowed`; the
  sign-in screen says new accounts are limited to approved email addresses,
  rather than that the sign-in was cancelled. Existing accounts sign in as
  before. → `hosted/sign_in.rs` `complete_sign_in`,
  `HostedError::SignUpNotAllowed`; `tests/hosted_scenarios/sign_in.rs`
  (`a_refused_sign_in_ends_it`)
- **Nobody is asked for a region; it is chosen once, for them.** The first
  `current_step` after sign-in on an account with no region times a few
  `GET /readyz` requests to each region's storage service (the first to each
  is not counted, since it pays for the connection), and chooses the fastest.
  A region that errors or takes over 3 seconds is left out; when none answers,
  the deployment's first region is chosen, so setup never stops here. The
  choice is permanent. A region another device already chose is not an
  error: the account is read again and setup moves on. `SetupStep::ChooseRegion`
  is no longer returned; the shells' region screens (RegionStep.svelte and the
  native ones) are unreachable until they are removed. → `hosted/account.rs`
  `choose_closest_region`, `choose_region`; guarded by
  `hosted/tests/closest_region.rs` and `tests/hosted_scenarios/account_lifecycle.rs`
  (`a_region_is_chosen_once`)
- **Sign-in opens the system browser and comes back to the app on loopback**
  _(desktop)_. Each sign-in listens on `127.0.0.1` on a port the OS picks and
  asks the API to redirect there (`http://127.0.0.1:<port>/sign-in`). The one
  `GET /sign-in` carrying this sign-in's `state` is answered with a "Return to
  FUTO Notes" page in the app's language and completed in Rust, which then
  stops listening; anything else that reaches the port — another path, another
  method, a stale tab's redirect — is turned away and the wait goes on. The
  redirect, its code and the tokens it buys never reach the webview. The wait
  ends after ten minutes, the API's own login window, and forgets the sign-in;
  Cancel ends it at once and closes the port. The devices list names the
  computer by its host name and OS ("giantmac (macOS)"). → `hosted_commands/loopback.rs`,
  `e2ee_hosted_begin_sign_in` / `e2ee_hosted_await_sign_in`,
  `hosted/sign_in.rs`; `hosted_commands/tests.rs`
  (`only_this_sign_ins_redirect_ends_it`, `stopping_a_waiting_sign_in_closes_its_port`)
- **Quitting while the browser is open does not lose the sign-in** _(desktop)_.
  The PKCE verifier and `state` are in the OS secret store before the browser
  opens; reopening the sync screen while the sign-in is young enough listens on
  the same port again, so the browser's return still lands. A port that is
  taken by then, or a sign-in too old to finish, is forgotten and the screen
  offers Log in with FUTO again. → `e2ee_hosted_resume_sign_in`,
  `HostedSetup::pending_sign_in_redirect`
- **Checkout and the customer portal open in the system browser through the
  app's existing opener** _(desktop)_, and the app waits for the account to be
  entitled (`GET /api/billing`) while a Cancel ends the wait. How a build may
  sell is Rust's `hosted_purchase_surface`: desktop and Android `direct` link out
  to the web checkout, and a deployment with no web rail says it cannot sell
  here; iOS sells through the App Store and links to the web on the US
  storefront only; Android `play` sells through Play only. The rule also says
  where the website may be named in plain text (`name_website`): only on Android
  `play` with no Play rail, never beside a store purchase and never on iOS
  outside the US. → `openExternalUrl.ts`, `e2ee_hosted_await_entitled`,
  `hosted/billing.rs`
- **A phone signs in through the app's own redirect scheme** _(iOS, Android)_.
  `tech.futo.notes:/sign-in` in release builds and `tech.futo.notes.dev:/sign-in`
  in dev builds: an `ASWebAuthenticationSession` with that callback scheme on
  iOS, an intent filter on Android whose redirect is handed to Rust even into a
  freshly started process. The sign-in in progress is in the secret store
  before the browser opens. → AuthSheet.swift + HostedSetupModel+SignIn.swift
  _(iOS)_, HostedSignInRedirectActivity.kt + HostedSetupSignIn.kt _(Android)_
- **Cancelling a wait ends that wait, and no later one.** Cancel, choosing
  another unlock door, or dismissing the checkout sheet or tab ends the wait
  already asked for, even before its first poll, and a cancel with no
  wait running (a tab's close reported after sign-in finished) does not end the
  next wait. → `HostedSetup::request_wait`,
  `futo-notes-ffi` `a_cancel_before_the_wait_starts_ends_it`, `hosted/tests/cancel_wait.rs`
  `a_cancel_with_nothing_waiting_does_not_end_the_next_wait` and
  `a_cancel_during_a_poll_ends_the_wait_when_the_poll_answers`
- **A vault password is at least 12 characters, with a strength estimate and no
  composition rules.** The minimum is read from Rust
  (`e2ee_hosted_min_vault_password_length`) so the button and the engine cannot
  disagree. The screen says the password is separate from the FUTO password and
  is never sent anywhere. The estimate is a local length-and-variety measure that
  refuses to call a long repeated character anything but weak; no password
  dictionary ships. **Choosing the first vault password and choosing a new one
  are one screen with two headings**, so the minimum, the meter, and the repeat
  field cannot drift apart between them. → `vaultPasswordStrength.ts` +
  VaultPasswordStep.svelte _(desktop)_, VaultPasswordStrength.swift +
  VaultPasswordStepView.swift _(iOS)_, VaultPasswordStrength.kt +
  VaultPasswordStep.kt _(Android)_
- **The recovery key is shown exactly once and cannot be shown again.** Rust
  returns it from `create_vault` and keeps no copy; a second create is refused
  with `vaultAlreadyExists`. The shell holds it in the wizard object alone —
  never persisted, never re-fetchable — so continuing past the screen ends it.
  The screen offers Copy and **Save file** _(desktop)_ / **Share**, the system
  share sheet _(iOS, Android)_, says plainly that FUTO cannot recover the vault
  without it, and gates Continue on an "I've saved my recovery key" checkbox.
  There is no type-back. What is saved or shared is the key and nothing else, so
  it pastes straight back into the unlock field. **The same screen shows a
  replacement key**, with one extra line saying the old one has stopped working.
  → `hosted/vault.rs` `create_vault` / `new_recovery_key`,
  RecoveryKeyStep.svelte _(desktop)_, RecoveryKeyStepView.swift _(iOS)_,
  RecoveryKeyStep.kt _(Android)_
