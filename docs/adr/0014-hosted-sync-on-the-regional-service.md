# Hosted sync signs in with OIDC and syncs through the account's region

> **Status: Proposed — needs maintainer approval.** It changes specified intent and the hosted
> sync payload (root `AGENTS.md`, "Stop and ask first": changing specified intent, sync payload). Once approved it replaces
> [ADR 0003](0003-hosted-sync-client-flow.md).
>
> **Amended by [ADR 0015](0015-hosted-vaults-have-no-password.md)**: decisions 5, 7 and 11 no
> longer mention a vault password, because hosted vaults have none. The recovery envelope is now
> the primary key material.

ADR 0003 was written against the server's earlier `origin/hosted-server` design, which never
launched: a Login Hand-off with polling, Polar billing, and one origin for blobs and metadata. The
hosted service that will launch is futo-notes-server MR !34 and its stack (branch
`feat/hosted-billing`, `953ff71`): OIDC sign-in with PKCE returning to the app, a storage service
per region, rotating storage refresh tokens, objects claimed by storage receipt, billing on the
web and in both stores, and a 30-day deletion grace period. The client follows it. Sources below
are files in that repository: `docs/openapi-hosted.yaml` ("the contract"), `docs/openapi-storage.yaml`,
and `docs/Hosted launch plan.md` ("the launch plan").

## Decisions

1. **Sign-in is OIDC with PKCE, back to the app on a redirect.** The API signs in against FUTO's
   account provider, Clerk (since 2026-12-01), over plain OIDC. Rust begins it
   (`begin_sign_in(redirect_uri, reauthenticate)` answers the URL of `GET /api/auth/oidc/start`)
   and completes it (`complete_sign_in(callback_url, device_name)` checks the redirect and swaps
   its one-time code at `POST /api/auth/oidc/token`). Shells open the URL and hand back the
   redirect; they decide nothing about it.
   - Redirects: `tech.futo.notes:/sign-in` in release builds, `tech.futo.notes.dev:/sign-in` in
     dev builds, and a loopback `http://127.0.0.1:<port>/sign-in` on desktop (launch plan,
     Decisions and A5; contract `startSignIn`).
   - The PKCE verifier and `state` are kept in the OS secret store before the URL is returned, so
     a phone that kills the app while the browser is in front still finishes the sign-in in the
     next process.
   - A redirect is completed only when it reaches the address this device asked for **and**
     carries this device's `state`; anything else is refused without sending anything and leaves
     the sign-in in progress alone. A sign-in is spent once the server has answered for it; only
     an answer that never arrived leaves it to retry.
   - `device_name` names the session in the devices list (launch plan A4).
   - Supersedes ADR 0003 decisions 1 and 11's hand-off and polling.

2. **The hosted address.** Production `https://notes.futo.cloud`, staging
   `https://notes-staging.futo.cloud` (launch plan, Decisions). The baked default and the
   internal builds' `FUTO_HOSTED_SERVER_BAKED` name them. Supersedes ADR 0003 decision 2's names.

3. **The step is derived from the account, billing and the vault, never remembered.** In order:
   no session → `SignIn`; a scheduled deletion → `PendingDeletion { purge_at }`; no region →
   `ChooseRegion`; no vault key material and an unentitled account on a deployment that sells
   subscriptions → `Subscribe`; no vault → `CreateVault`; a vault this device cannot open →
   `Unlock`; otherwise `Ready`. The saved session is checked with `GET /api/account`, which, unlike
   the sync routes, answers during a pending deletion (contract `getAccount`). `Subscribe` exists
   only in the no-vault shape: reads, pairing and unlocking are not gated, so a lapsed account
   with a vault unlocks and reads (launch plan C4; contract `createPairing`); its first refused
   write shows the "Sync paused, subscribe" banner (product owner, 2026-11-17). Supersedes ADR 0003
   decision 3.

4. **A region is chosen once.** `PUT /api/account/region`'s `409 region_already_chosen` is not a
   failure: the account is read again and the region it has is the answer (contract
   `chooseRegion`).

5. **What the device keeps.** The vault key, the session token, the rotating storage refresh token
   (with the region endpoint beside it), and, while the browser is open, the sign-in in progress.
   The refresh token is written before the access token it came with is used, and the access token
   stays in memory (launch plan A1; contract `exchangeStorageToken`). The vault password is never
   kept. Amends ADR 0003 decision 4.

6. **QR pairing is unchanged in shape** and runs on the hosted relay: a pairing lives five minutes
   from creation, collecting the key spends it, and unknown, expired, collected and another
   account's pairings are one identical `404` (launch plan B2; contract `createPairing`,
   `collectPairing`, `deliverPairingKey`). ADR 0003 decision 5 stands.

7. **The recovery envelope** is three fields, all or none, on the hosted key material. A key `PUT`
   replaces both envelopes, so changing the vault password sends the recovery envelope again in the
   same request, and a new recovery key sends the password envelope back unchanged (launch plan B1;
   contract `putCollectionKey`). Recovery-key format and vault-password rules (ADR 0003 decisions 6
   and 7) stand.

8. **Billing.** One plan, sold on the web (Stripe), in the App Store and on Play (launch plan,
   Decisions).
   - The account card reads `GET /api/billing`: entitlement, status, source, renewal,
     `store_account_token` and the rails the deployment offers.
   - Web checkout and the web portal open in the system browser; `409 already_subscribed` and
     `409 managed_by_store` are named errors (contract `createCheckout`, `getBillingPortal`).
   - Store purchases go to `submit_app_store_transaction` and `submit_play_purchase`; a
     subscription bound to another FUTO account is `409 store_subscription_owned_elsewhere` and is
     never named or moved (launch plan C1).
   - **How a build may sell is one Rust rule**, `hosted_purchase_surface(distribution, rails)`,
     modelled on the license's `license_purchase_surface` (ADR 0005, 0009): desktop and Android
     `direct` link out to the web where the deployment has it; iOS sells through the App Store and
     Android `play` through Play, always and only, with no web checkout on any storefront and
     whether or not the deployment configured that store (amended by the product owner,
     2026-11-18; it was a US-only web link on iOS and store buttons only on a configured rail).
   - A refused write is `402 subscription_required`, one verdict per cycle. Storage refusing an
     upload with a read-only token (`403 write_not_allowed`) is the same verdict, and a cycle that
     meets it exchanges once for a new token in case the account has subscribed since
     (contract, "Billing"; storage `WriteNotAllowed`). There is no storage quota, so no `507`.
   - Supersedes ADR 0003 decision 8.

9. **Deleting the account needs a recent sign-in.** `403 reauthentication_required` sends the
   person through a sign-in with `reauthenticate`, then the delete is retried. A sign-in that
   replaces this device's session signs the old one out, so it never lingers in the devices list
   (launch plan A7; contract `deleteAccount`). A pending deletion stops sync with its `purge_at`,
   which every refusal carries, and restoring is idempotent (contract `PendingDeletion`,
   `restoreAccount`).

10. **Devices.** The devices list is `GET /api/sessions`; revoking this device's own session signs
    this device out exactly as sign-out does (contract `revokeSession`). Sign out is otherwise ADR
    0003 decision 9.

11. **Changing the vault password and issuing a new recovery key** ask for no current secret and
    are guarded by the revision the person was looking at, as ADR 0003 decision 10 says, under
    decision 7's replace-both rule.

12. **First syncs are batched.** A regional vault uploads up to a hundred notes in one framed
    `POST /blobs/batch-upload` and claims their receipts in one `POST .../objects/batch`, each entry
    under its own Mutation-Id; an entry whose receipt is refused or whose frame failed goes again
    on its own (launch plan A6).

13. **Errors are read by status and `code`, never the message.** Hosted routes answer
    `{statusCode, code, message, requestId}`; sync routes keep `{error}` and add `code` for hosted
    refusals (contract, "Two error shapes"). Each code a person acts on is its own variant across
    UniFFI and the Tauri contract.

14. **Rust owns the sequence**, as ADR 0003 decision 11 said, with this surface: `begin_sign_in`,
    `complete_sign_in`, `cancel_sign_in`, `current_step`, `regions`, `choose_region`, `account`,
    `delete_account`, `restore_account`, `sessions`, `revoke_session`, `billing_status`,
    `begin_checkout`, `await_entitled`, `billing_portal`, `submit_app_store_transaction`,
    `submit_play_purchase`, `hosted_purchase_surface`, `hosted_portal_surface`, the three vault
    doors, pairing, `connect_sync` / `sign_out`, `holds_vault` / `forget_vault` (decision 18), and
    `signed_out_page` / `account_page` (decisions 21 and 22).

15. **Tests run against the server's own test stack.** A server release ships `api`, `storage`
    and `mock-oidc` plus a compose bundle; tests sign in through mock-oidc's `/test/authorize?sub=`
    and subscribe through the mock web checkout (`docs/Hosted test stack.md`). The in-test stub
    mirrors the same doors so CI runs the same scenarios. Supersedes ADR 0003 decision 12's
    stand-in mode.

16. **A hosted secret belongs to a server as well as a vault.** Every platform keeps each one under
    `<slot>|<server>|<root>`: the desktop keyring's account, the iOS Keychain account and the
    Android preference key have that one shape and the same slot names. A setup pointed at any
    other server — a debug override, a webview that names one — finds nothing to send there. The
    phones take the server from Rust (`hosted_server_url()`, the baked address or a debug build's
    `FUTO_HOSTED_SERVER`) and build both the setup and the store from that string. Items a
    dev build kept per vault only, before this, are adopted onto the current server's keys on
    first use — all or nothing, never merged into a set the server already has — and removed.
    Only debug builds adopt: release-config internal builds (TestFlight, Android prereleases) wrote
    per-vault items against the earlier design's staging server, and moving those onto another
    server would hand it one server's tokens and key, so a release build leaves them unread.

17. **iOS keeps every hosted item backup-restorable** (product owner, 2026-11-17). The vault key,
    the session token, the storage refresh token, the vault account and the sign-in in progress
    are `kSecAttrAccessibleAfterFirstUnlock` — never `…ThisDeviceOnly` and never
    `kSecAttrSynchronizable` — and all are written in place (`SecItemUpdate`, adding only when
    absent). A phone restored from an encrypted backup therefore comes back with a consistent set:
    the key, the account it belongs to and both tokens. Items an earlier dev build wrote as
    `…ThisDeviceOnly` (or `WhenUnlocked`) are written again with the new accessibility when they
    are adopted (decision 16). **The trade-off:** restoring that backup onto a *second* phone while the first is
    still in use puts one refresh-token chain on two devices; the first exchange on one spends the
    token the other holds, and the server's reuse detection (`refresh_token_reused`) signs both
    out. Each then signs in again; nothing is lost. Supersedes the plan's `…ThisDeviceOnly` choice.
    Android is unaffected: its secrets are sealed by a non-exportable Keystore key, so a restored
    backup cannot open them.

18. **"Forget this vault"** (product owner, 2026-11-17). The sign-in screen on desktop, iOS and
    Android offers it whenever this device still holds part of a hosted vault (`holds_vault`: the
    key, the account it belongs to, a session or refresh token), after a confirmation. It exists
    for a device revoked from another one: it keeps its vault key and the account that key belongs
    to, so a sign-in to any other account is `SignInAccountChanged`. Rust owns the sequence
    (`forget_vault`): the same steps as sign-out — revoke whatever session is still held,
    best-effort; forget the vault key, the vault account, the session and refresh tokens, the
    region endpoint and any sign-in in progress; demote this vault's sync state as disconnect does.
    The key goes before the account that pins it, and the account only once the key is gone, so a
    refused delete never leaves an ownerless key. A slot the store cannot read counts as held, so
    the way out stays offered. The notes on disk stay. Puppet drives it as `ForgetVault` on every platform.

19. **Managing a web subscription is its own Rust rule**, `hosted_portal_surface(distribution)`,
    beside `hosted_purchase_surface` (product owner, 2026-11-17). Today its answer matches where
    web checkout is allowed: desktop and Android `direct` link to the web portal; Android `play`
    and iOS, on every storefront, name the website as plain text (amended 2026-11-18: iOS no
    longer links to the portal on the US storefront). The shells read it for
    Manage subscription and never the checkout flag, so the two can diverge without a shell change.
    A store subscription is managed in its store whatever it says.

20. **Self-hosted keeps its own token in the webview** (product owner, 2026-11-17). The self-hosted
    flow still hands its session token to the desktop webview (`e2ee_session_token_get`); only
    hosted secrets stay in Rust (decision 5).

21. **Signing out reaches the browser, and the next sign-in asks for credentials** (2026-12-01).
    Clerk has no logout endpoint, so signing out of the app left the sign-in browser signed in to
    the FUTO account and the next sign-in went straight back into it.
    - Signing out, forgetting the vault and revoking this device record that the next sign-in
      must ask for credentials; `begin_sign_in` then adds `prompt=login`, and only a completed
      sign-in clears it. The flag lives with the hosted secrets (slot `sign-in-fresh`, decision
      16), outlives the sign-out that sets it, and failing to read or write it never fails a
      sign-out or a sign-in.
    - After Sign out the shell opens the server's `/account/sign-out` page (Rust's
      `signed_out_page`), which ends the Clerk session in that browser: in the non-ephemeral iOS
      auth sheet and the Android Custom Tab the person signs in with, handing the browser back on
      `tech.futo.notes[.dev]:/return` (`app_return_uri`), which closes the sheet or pops the tab
      and completes nothing; on desktop in the system browser with no `redirect_uri`, because the
      loopback listener is one-shot and completes sign-ins. It opens once this device is signed
      out, and nothing here depends on it loading.

22. **Manage FUTO account** (2026-12-01). The account card on every platform opens the server's
    `/account?sub=` page (`account_page`) in that same browser, which opens Clerk's account screen
    once it has checked the browser is signed in as `sub` — the new `sub` of `GET /api/account`.
    The phones pass the same return address for its Done button; desktop passes none. A server
    that sends no `sub` still reads as an account (an empty `sub`), and the button then opens
    nothing.

ADR 0003 decision 13 (the build-time flag) stands.

## Consequences

- Shells now hand Rust a redirect: an `ASWebAuthenticationSession` callback scheme on iOS, an
  intent filter on Android, a loopback listener on desktop. Until they do (plan M3, M4) the hosted
  wizard cannot finish signing in on any platform.
- The native secret stores need two more durable entries: the storage refresh token and the
  sign-in in progress (plan M4).
- Store purchase sheets are shell work over the Rust calls above (plan M5).
- Decided by the product owner on 2026-11-17:
  - A web subscriber on iOS is not linked to the web portal: no link or call to action to a
    non-App-Store purchase surface (ADR 0005); the app names the website as plain text. On
    2026-11-18 this was extended from outside the US to every storefront, and iOS lost its web
    checkout entirely.
  - A lapsed account with a vault is not offered Subscribe before it unlocks (decision 3).
  - Session and storage tokens stay in Rust: shells and the desktop webview receive state and
    results, never a raw session or refresh token (plan M3, M4).
- Decisions 17–20 were made by the product owner on 2026-11-17, after plan M3 and M4.
