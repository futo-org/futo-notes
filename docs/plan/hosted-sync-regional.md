# Hosted sync on the regional server

The client's hosted sync was built against the server's earlier `origin/hosted-server`
design, which never launched. That design used a Login Hand-off with polling, Polar
billing, and one origin for both blobs and metadata. The hosted service that will launch is
`futo-notes-server` MR !34 and differs from it in several ways:

- **Sign-in:** OIDC with PKCE through the API, returning to the app on a redirect.
- **Storage:** blobs go to a storage service in the user's region, chosen once.
- **Tokens:** a rotating storage refresh token buys 24 h storage access tokens.
- **Writes:** object writes name a storage receipt.
- **Account deletion:** a 30-day grace period.

This plan is what the client has to change to use that server. The server half is
`docs/Hosted launch plan.md` in futo-notes-server. Decisions are recorded there and
summarised below.

[ADR 0003](../adr/0003-hosted-sync-client-flow.md) decisions 1, 3, 8 and 10 are superseded,
and decisions 5 and 6 are partly superseded. A new client ADR replaces it in M2. Under
AGENTS §11 that is a change of specified intent and a sync-payload change, so it needs
maintainer approval. `hosted-sync-client-flow.md` and this file are deleted when that work
ships (archive rule).

## Decisions (2026-11-17, product owner)

- **Vault unlock:** passphrase, recovery key and QR pairing all stay. The server adopts the
  recovery-envelope fields and the `/api/pairings` relay exactly as the client already sends
  them (the server's earlier ADRs 0006 and 0008), so that client code mostly survives.
- **Billing:**
  - A flat $5/month on the web, $5.75/month through the App Store and Play.
  - Web, App Store and Play subscriptions all ship at launch.
  - The web provider is pluggable and not chosen yet.
  - Writes answer `402 subscription_required`; reads are never gated.
  - There is no storage quota, so `507` goes away.
  - A lapsed account is read-only, then purged 90 days later. The server emails the
    user when the account lapses, 7 days before the purge, and after it.
  - Family Sharing is off.
  - A store subscription stays with the FUTO account it was bought under. On a second
    FUTO account, submitting it or tapping "Restore Purchases" answers `409
    store_subscription_owned_elsewhere`. The app then says the subscription belongs to
    another FUTO account, without naming it, and offers to sign in with that account or
    subscribe on the web.
- **Redirect scheme:** `tech.futo.notes` for release builds and `tech.futo.notes.dev` for
  dev builds. Desktop uses a loopback redirect.
- **Deleting an account needs a recent sign-in.** On `403 reauthentication_required` the
  app signs in again with `reauthenticate=true`, which forces the provider to ask for
  credentials, then retries.
- **Hosts:**
  - Prod: `https://notes.futo.cloud`
  - Staging: `https://notes-staging.apps.futo.network`

  The baked default in `crates/futo-notes-sync/src/hosted/address.rs` and the internal builds'
  `FUTO_HOSTED_SERVER_BAKED` moved from `notes-sync.futo.org` and `staging-notes-sync.futo.org`
  in M2.
- **Lapsed accounts with a vault** unlock and read first; Subscribe is offered by the banner on the
  first refused write, not as a setup step.
- **iOS outside the US** never links a web subscriber to the web portal (ADR 0005).
- **Tokens stay in Rust.** Shells and the desktop webview get state and results, never a raw
  session or refresh token (M3, M4).
- **Server contract additions before MR !34 merges:**
  - token rotation that survives a lost response;
  - a stable `code` on every error;
  - `blob_storage: "regional"` in the capability document;
  - `device_name` on sign-in;
  - batch upload and batch claim;
  - released hosted binaries plus a compose bundle for this repo's CI.

## Decisions after M3 and M4 (2026-11-17, product owner)

Recorded in ADR 0014, decisions 16–20.

1. **iOS Keychain:** every hosted item — vault key, session token, storage refresh token,
   vault account — is `kSecAttrAccessibleAfterFirstUnlock`, never `…ThisDeviceOnly` and never
   `kSecAttrSynchronizable`, so a restored phone has a consistent set. Items a dev build wrote
   as `…ThisDeviceOnly` are migrated. Trade-off: restoring a backup onto a *second* phone while
   the first is in use shares one refresh-token chain, and the server's reuse detection signs
   both out.
2. **"Forget this vault"** on the hosted sign-in screen on desktop, iOS and Android: clears the
   stored vault key, the vault account and any session or refresh token for that vault; the
   notes stay. For a remotely revoked device that wants another account. Confirmation, a
   `ForgetVault` Puppet verb everywhere, Rust owns the sequence (`forget_vault`).
3. **A separate portal rule**, `hosted_portal_surface(distribution, storefront)`, beside
   `hosted_purchase_surface`. Same outcome today (link where web checkout is allowed, plain text
   on Android `play` and non-US iOS); the shells read it for Manage subscription.
4. **Self-hosted** keeps handing its own session token to the webview.

Also settled while merging M3 and M4: every platform keeps a hosted secret per server as well
as per vault (`<slot>|<server>|<root>`), and every device name carries its OS.

## What carries over and what goes

**Carries over:**
- the Rust `HostedSetup` skeleton;
- the per-vault secret-store port;
- deriving the wizard step from server facts;
- the passphrase, recovery-key and pairing flows (pointed at the new endpoints);
- 402 handling;
- SSE and its safety poll;
- Mutation-Id recovery;
- the batch-download frame parser;
- the hosted vs self-hosted credential rule.

**Goes:**
- the Login Hand-off with polling;
- Polar checkout in `ASWebAuthenticationSession` and in a Custom Tab on the store builds, which
  ADR 0005 already flags as non-compliant;
- `507` and the quota UI;
- `/blob-objects` uploads on hosted;
- the `STANDIN_MODE` harness.

## Gaps by layer

### Rust: `futo-notes-sync`, `-core` and `-ffi` own the sequence

| # | Change | Where |
|---|---|---|
| R1 | Storage-token broker. Persist the rotated refresh token through the secret port **before** using the access token, and keep the access token in memory. Retry an exchange whose response was lost: the server answers it idempotently. Map `region_required` to the region step, `refresh_token_reused` to sign-in, and `account_pending_deletion` to the pending-deletion state. | new `server/storage_token.rs`; `checkpoint.rs` |
| R2 | A second base URL (the region endpoint) and the hosted error shape `{statusCode, code, message, requestId}`. A storage 401 triggers one refresh, then a retry. | `server/mod.rs` |
| R3 | Regional blob transport, chosen by `blob_storage`. Upload to `<region>/blobs` (and `/blobs/batch`) and keep the receipts. Create or update objects with `receipt` (and the batch claim). Download from `<region>/blobs` and `/blobs/batch` with the existing frame parser. Self-hosted keeps `/blob-objects`. | `server/objects.rs`, `upload*.rs`, `download_batch.rs` |
| R4 | Receipt outcomes. On `receipt_used`, upload again **and** rotate the pending create's `Mutation-Id`, saving the checkpoint first; never rotate on a lost response. On `receipt_invalid` or `receipt_expired`, upload again under the same id. Needs adversarial review. | `create_identity/*`, `checkpoint.rs` |
| R5 | The secret port stores the storage refresh token (and the region endpoint). `has_saved_vault` requires it, and `sign_out` deletes it. | `hosted/secrets.rs`, FFI |
| R6 | OIDC sign-in replaces the hand-off. `begin_sign_in(redirect_uri) → url` creates and persists the PKCE verifier and `state`, so a process death while the browser is open survives. `complete_sign_in(callback_url)` checks `state`, handles `error=` (including `invalid_request`), posts `/api/auth/oidc/token` with `device_name`, and stores the session and refresh tokens. | `hosted/mod.rs`, `server/hosted.rs` |
| R7 | Steps come from `GET /api/account` and `GET /api/billing`. The order is SignIn, ChooseRegion, Subscribe, CreateVault or Unlock (passphrase, recovery key, pairing), Ready, with PendingDeletion as a separate state. | `hosted/vault.rs` |
| R8 | New calls: regions, choose region (a 409 `region_already_chosen` counts as success, then re-read), account, delete account, restore, sessions, revoke session (revoking the current one signs out). | `server/hosted.rs` |
| R9 | Errors. Add `AccountPendingDeletion{purge_at}`, `NoRegion`, `ReceiptUsed`, `ReceiptInvalid` and `SessionRevoked`. Drop `507`/`VaultFull`. The live loop and session healing **stop** on 403: today the 403 is unhandled and the loop would keep reconnecting. | `hosted/error.rs`, `sync/outcome*`, `runner.rs`, `connected_stream.rs` |
| R10 | Billing calls move to the new contract (`GET /api/billing`, web checkout and portal). Add `submit_app_store_transaction` and `submit_play_purchase`, plus a `hosted_purchase_surface(platform, distribution, storefront)` rule so no shell decides it, and `hosted_portal_surface` beside it for Manage subscription. | `server/hosted.rs`, `hosted/mod.rs` |
| R11 | Point pairing and recovery at the server's hosted routes. The names stay; verify against the server's OpenAPI once it lands. | `pairing.rs`, `vault.rs`, `rewrap.rs` |
| R12 | FFI and specta surface, as one lockstep commit that regenerates the Swift and Kotlin bindings. | `ffi/src/sync/hosted*.rs`, `errors.rs` |
| R13 | Rewrite `tests/hosted_stub/` and `tests/hosted_scenarios/*` for the new contract: OIDC redirect and PKCE, token rotation (including a lost response), regions, receipts, batch, pairing, recovery and billing. | `crates/futo-notes-sync/tests/` |

### Desktop (Tauri and `src/`)

- **Sign-in:** a loopback redirect listener on `127.0.0.1:0` that answers one GET and hands
  the URL to `complete_sign_in`. It avoids the `futonotes` deep-link dispatcher, which
  currently sends every URL to the license handler.
- **Keyring:** an entry `storage-refresh:<root>`, overwritten in place.
- **Hosted controller and wrappers:**
  - sign-in becomes start, browser, redirect, complete;
  - add region, account, devices, delete and restore;
  - billing reads `GET /api/billing`;
  - checkout opens in the system browser.
- **Screens:**
  - a region picker that says the choice is permanent;
  - an account card from `GET /api/account`;
  - a devices list;
  - delete account;
  - a pending-deletion banner with Restore;
  - the 402 banner driven by the sync outcome, not only while the sync screen is open.
- **Clean-up:** remove the 507/quota strings and banners and `window.__testSync`'s stand-in
  members. The test hook delivers the redirect and picks a region.

### iOS

- **Sign-in:** `ASWebAuthenticationSession` with `.customScheme("tech.futo.notes")` (the
  `.dev` scheme in dev builds), handing
  the callback URL to Rust. Delete the hand-off polling and `HostedWait`.
- **Hosted secret storage:** Keychain items written with `SecItemUpdate`, falling back to
  add; delete-then-add can lose a rotated token on a crash. All are
  `kSecAttrAccessibleAfterFirstUnlock` and never synchronizable (decision 1 above).
- **Billing:**
  - a StoreKit 2 auto-renewable subscription, in its own group, separate from the
    `com.futo.notes.license` non-consumable;
  - `purchase(options: [.appAccountToken(store_account_token)])`;
  - post the `jwsRepresentation`, and only call `finish()` after the server answers 2xx;
  - a `Transaction.updates` listener modelled on `LicenseAppStore.swift`;
  - manage the subscription through `AppStore.showManageSubscriptions`;
  - follow ADR 0005/0009 storefront rules for any web link; no in-app web checkout.
- **Screens:**
  - a region step;
  - the pending-deletion state, with no healing on 403;
  - devices and delete account.

### Android

- **Sign-in:** an intent filter for `tech.futo.notes` (`tech.futo.notes.dev` in dev builds).
  - `MainActivity.onNewIntent` currently sends every VIEW intent to the license handler, so
    auth must be split out.
  - Handle the redirect in `onCreate` without the `savedInstanceState == null` guard.
  - Pass it to Rust before `CustomTabsAuthSheet` reads the return as a dismissal.
- **Durable secret writes:** `commit()` instead of `apply()`, surfacing errors, so a rotated
  token provably reaches disk.
- **Billing:**
  - `play` flavour: Play Billing with `setObfuscatedAccountId(store_account_token)`, then
    post the purchase token.
  - `direct` flavour: the web checkout in a Custom Tab. No Play services, per ADR 0007.
- **Screens:**
  - a region step;
  - the pending-deletion state, with no healing on 403;
  - devices and delete account.

### CLI

Hosted stays out of scope (`docs/spec/cli.md`). The server has no device-authorization
grant, so a headless login would need a pasted redirect URL.

## Puppet

Every user-triggerable control on the new screens is a `futo-puppet` verb on all three
platforms (`check-puppet-verbs`, `scripts/puppet-controls-allowlist/*.json`). QA and agents
drive the hosted flow through `just puppet`.

- **Keep:**
  - `CreateVault`
  - `ChangeVaultPassword`, `OpenVaultPasswordChange`, `CancelVaultPasswordChange`
  - `SelectUnlockMethod`
  - `CopyRecoveryKey`, `ReplaceRecoveryKey`
  - `CancelPairing`
  - `SignOutOfFuto`
  - `ClearSyncStatus`
- **Rework:**
  - `CancelWaitingForBrowser`: cancel the pending redirect instead of the hand-off poll.
  - `ManageSubscription`: open the web portal or the store's own screen, depending on the
    source.
- **Add:**
  - `StartSignIn`
  - `ChooseRegion`
  - `Subscribe`, per rail
  - `RestoreAccount`
  - `DeleteAccount`
  - `RevokeDevice`
  - `ForgetVault`
- **Sign-in leaves the app.** The system browser, `ASWebAuthenticationSession` and Custom
  Tabs are outside anything Puppet can drive. Debug builds therefore need a debug-only way to
  finish sign-in: a verb that takes a test `sub`, gets the redirect from mock-oidc's
  `/test/authorize?sub=` and calls `complete_sign_in`. It must never exist in a release build
  (dev/prod guard).
- **Store purchase sheets are OS UI:**
  - iOS debug builds use a StoreKit Testing configuration.
  - Android uses Play license testers.
  - The server side uses the billing mock providers and the `/dev` panel to grant, lapse or
    refund a subscription.

## Tests, QA and spec

- **Pin and harness.** `scripts/sync-server-pin.json` pins a server release that ships
  `api`, `storage` and `mock-oidc` together with a compose bundle (Postgres, MinIO). The
  harness starts that bundle instead of `STANDIN_MODE`, and signs in through mock-oidc's
  `/test/authorize?sub=`.
- **Cross-platform scenarios.** Rewrite the existing ones: first sync, passphrase unlock,
  recovery-key unlock, pairing, sign-out keeps notes, restart resumes, lapsed subscription.
  Add new ones:
  - region choice;
  - token rotation with a dropped response;
  - re-upload after `receipt_used`;
  - pending deletion, then restore;
  - device revocation;
  - a batch first sync.
- **QA stories** (`docs/qa/hosted-sync-*.md`), rewritten around:
  - the redirect returning without Back;
  - dev and release builds installed side by side;
  - the app process dying while the browser is open;
  - killing the app during a token exchange;
  - StoreKit sandbox and Play test purchases;
  - delete, then restore.
- **Spec.** Rewrite `docs/spec/sync/hosted-sync/*` (sign-in, account and billing). Update the
  drift registry entries (`hosted-sync-banner-rule.json`, `hosted-sync-shell-presentation.json`)
  in the same commits as the shells.

## Milestones

| | Depends on | Scope |
|---|---|---|
| M1 | Server A1–A5, D | R1–R5, R9, start of R13. Rust transport against the dev stack. |
| M2 | Server B | R6–R8, R11, R12; new client ADR |
| M3 | M2 | Desktop: loopback sign-in, keyring, wizard, account card; harness on the hosted bundle |
| M4 | M2 | iOS and Android sign-in, durable secrets, wizard (in parallel) |
| M5 | Server C | Billing on every rail: R10, StoreKit, Play Billing, web checkout; 402 UI |
| M6 | M3–M5 | Account lifecycle (pending deletion, restore, devices, delete); move self-hosted users to hosted; QA on real devices; spec rewrite |

## Open questions

1. Key derivation for hosted: keep Argon2id, or use self-hosted's PBKDF2? What happens to
   vaults already created on staging?
2. Region UX: a default from the locale? Where does the "permanent" confirmation sit?
3. Devices and account deletion: native screens in all three apps, or a link to the
   server's `/dashboard`?
4. Moving a self-hosted or local user to hosted: re-wrap the existing vault key, or start a
   new vault?
5. Should the 24 h access token persist across cold starts, or stay in memory only?
6. Does the subscription include the license's cosmetics, and is there a discount for
   existing license holders?
