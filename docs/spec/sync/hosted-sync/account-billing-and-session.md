### Account, billing and session

- **The account card reads the account and billing** (`GET /api/account`,
  `GET /api/billing`) and shows the email, the region, how much is stored, the
  subscription state in words ("Active", "Payment failed. In 4 days, sync
  pauses.", "Expired"), where it was bought, the signed-in devices, "Manage
  subscription", "Change vault password", "New recovery key", Sign out and
  Delete account. The app writes no billing state. A web subscription is managed
  in the web portal, a fresh one-shot URL minted per press and opened in the
  system browser; one bought in the App Store or on Play is managed in that
  store, which the card says in words instead of offering the button _(desktop)_.
  → `subscriptionState.ts` + HostedAccountCard.svelte _(desktop)_,
  SubscriptionState.swift + HostedAccountCardView.swift _(iOS)_,
  SubscriptionState.kt + HostedAccountCard.kt _(Android)_
  > **Gap:** the iOS and Android cards show no region, usage, source, devices
  > or Delete account yet (plan M4, M6).
- **A refused write is a banner, not an error, and only a refused write raises
  it.** Once a write is refused for want of a subscription (`402
  subscription_required`, or storage refusing a read-only token), the sync
  screen shows **Sync paused** with a Subscribe button and says that notes from
  other devices still arrive. Nothing says so before: a lapsed account with a
  vault unlocks and reads first (ADR 0014, decision 3). Reads are never gated,
  and there is no storage quota, so nothing is ever "full". → `hostedBanner.ts`
  _(desktop)_, HostedSetupModel.swift _(iOS)_, HostedSetupModel.kt _(Android)_;
  `tests/cross-platform-sync.mjs` (`hosted lapsed subscription pauses writes and
  keeps reads`) proves the banner, its absence before the refused write, the read
  still arriving and the held-back write going up after Subscribe, on the real
  desktop app
  > **Gap:** iOS and Android still raise the banner from a billing reading as
  > well, and keep a "Vault is full" case nothing can reach (plan M4).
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
  sign-in** _(desktop)_. The confirmation says the account and the notes stored
  with FUTO go in 30 days, that other devices are signed out now, that the notes
  on this computer stay, and that an App Store subscription is cancelled in the
  App Store. A session that signed in more than ten minutes ago is sent through
  the browser again with the provider asked for credentials
  (`reauthenticate=true`); the new session replaces this device's, sync is
  handed it at once, and the deletion is sent again. Abandoning that sign-in
  deletes nothing. → `createHostedSyncSettings.svelte.ts` `deleteAccount`,
  `hosted/account.rs` `delete_account`; `tests/cross-platform-sync.mjs`
  (`hosted pending deletion then restore`)
- **A pending deletion is its own screen, with the purge date and Restore**
  _(desktop)_. Sync stops (every sync route answers `403
  account_pending_deletion`) and the notes on this computer stay. Restore cancels
  the deletion and sync starts again; past the grace period it says the account
  can no longer be restored. → PendingDeletionStep.svelte, `hosted/account.rs`
  `restore_account`
- **The devices list names every signed-in session and can sign any of them
  out** _(desktop)_. Each row is the name the device signed in with, or its
  User-Agent when it gave none, with "This device" or when it was last used.
  Revoking asks first; revoking this device signs it out exactly as Sign out
  does. → HostedAccountCard.svelte, `hosted/account.rs` `revoke_session`;
  `tests/cross-platform-sync.mjs` (`hosted revoking a device signs it out`)
- **Changing the vault password and issuing a new recovery key ask for no
  current secret.** This device already holds the vault key, and a device set up
  by scanning a QR code never knew the vault password, so requiring it would
  lock that device out of both actions. The new vault password is typed twice on
  the same screen the wizard uses to choose the first one; the new recovery key
  appears on the wizard's own save screen, and the old one stops working the
  moment it does. → `hosted/vault.rs` `change_vault_password` /
  `new_recovery_key`, `e2ee_hosted_change_vault_password` /
  `e2ee_hosted_new_recovery_key`; `tests/hosted_scenarios/mod.rs`
  (`a_new_vault_password_replaces_the_old_one`,
  `a_new_recovery_key_invalidates_the_old_one`)
- **Each re-wraps one envelope and sends both.** Changing the vault password
  rebuilds the password envelope and carries the recovery envelope back
  unchanged; a new recovery key does the reverse. A `PUT` of key material
  replaces the whole of it, so leaving the other envelope out would delete a
  working door rather than leave it alone (server ADR 0006, rule 2). Neither
  changes the vault key itself, which is why notes already stored stay readable.
  → `tests/hosted_scenarios/mod.rs`
  (`changing_the_vault_password_keeps_the_recovery_key_working`)
- **A re-wrap is guarded by the revision the person was looking at.** The engine
  remembers the `key_updated_at` of the key material it last read and sends it as
  `previous_key_updated_at`; a server that has moved on answers `409` with the
  authoritative material. That surfaces as `vaultKeyChangedElsewhere` — "your
  vault's key was changed on another device, try again" — and nothing is
  overwritten. The engine adopts what the refusal carried, so the person's own
  second press lands with no re-read to ask for. Re-reading at the moment of the
  write instead would quietly overwrite the other device's change.
  → `server/mod.rs` `rewrap_key`, `hosted/vault.rs` `rewrap`;
  `tests/hosted_scenarios/mod.rs`
  (`a_stale_key_revision_is_refused_and_clears_on_retry`,
  `a_stale_recovery_key_revision_is_refused`)
- **A device that does not hold the vault key can do neither**, and is told so
  (`vaultLocked`) rather than shown a screen that cannot work.
  → `tests/hosted_scenarios/mod.rs`
  (`a_locked_device_cannot_change_the_vault_password`)
- **A vault-password change on one device reaches no other device.** The vault
  key is unchanged, so every other device keeps the key it already holds, stays
  on the account card rather than being sent back to a wizard, and keeps
  syncing — it is never told anything happened. → `tests/hosted_scenarios/mod.rs`
  (`changing_the_vault_password_leaves_another_device_untouched`,
  `changing_the_vault_password_leaves_another_device_syncing`, which run against
  the hosted test stack (`hosted_stack.rs`) as well as the in-test stub)
- **Sign out is one action**: it revokes the session on the server (best
  effort), deletes every hosted secret from the OS secret store — the vault key,
  the session and storage refresh tokens, the region, the vault's account and any
  sign-in in progress — and demotes this vault's sync state exactly as disconnect
  does; desktop clears the shown "last synced" time on both paths, through the
  same `clearLastSyncedAt` call, and stops listening for a browser. It asks for
  confirmation first. The notes on disk are untouched. There is no
  locked-but-signed-in halfway state. → `hosted/vault/session.rs` `sign_out`,
  `syncServiceE2ee.ts` `disconnectE2ee` / `forgetHostedE2ee`
- **An expired hosted session is a trip to the browser, never a vault reset.**
  `invalid_session` surfaces as "log in again"; the vault key, the object map,
  the pull cursor, and every note stay exactly where they are. → `hosted/mod.rs`
  `HostedError::SignInAgain`, `hostedSyncErrors.ts` _(desktop)_,
  HostedSyncErrors.swift _(iOS)_, HostedSyncErrors.kt _(Android)_
- **The device keeps its hosted secrets in the OS secret store, keyed per notes
  root; the vault password is never stored.** They are the 32-byte vault key and
  the FUTO account it belongs to, the session token, the rotating storage refresh
  token and its region's address, and, while the browser is open, the sign-in in
  progress. A device set up by password and one set up by recovery key are
  indistinguishable afterwards, and neither is asked for a password again.
  On desktop each is its own keyring entry, written by overwriting in place and
  never by a delete then an add, so a crash between the two cannot lose a
  freshly rotated refresh token; the hosted session token has an entry of its
  own, apart from the self-hosted one the webview reads. **No session or refresh
  token reaches the webview**, in a debug build either: commands answer who is
  signed in and how a step ended, never a token. On iOS that store is the
  Keychain, under the same config-separated service the sync password uses, so a
  debug build can never read the production vault's key. On Android it is the
  Keystore-backed `SecureStore`, whose AES-256/GCM key never leaves the Keystore
  and whose prefs live under the build's own application id, so a debug build
  cannot read the production vault's key either; a write that the Keystore does
  not keep is an error rather than a device that looks set up. →
  `password_store.rs` `KeyringVaultSecrets` _(desktop)_, Keychain.swift +
  KeychainVaultSecretStore.swift _(iOS)_, SecureStore.kt +
  KeystoreVaultSecretStore.kt _(Android)_
  > **Gap:** the iOS and Android stores keep the sign-in in progress and the
  > storage refresh token in no slot yet, and iOS writes by delete-then-add
  > (plan M4).
- **An address that does not offer hosted sign-in says so** rather than opening a
  browser onto a route that is not there. The capability document is probed
  before the first sign-in begins. → `e2ee_hosted_probe`
