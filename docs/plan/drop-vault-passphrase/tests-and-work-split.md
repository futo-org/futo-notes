# Drop the vault passphrase: test plan and work split

Part of the design in [`../drop-vault-passphrase.md`](../drop-vault-passphrase.md). The
product-owner amendments there override this part where they disagree.

## 9. Test plan

### Rust unit tests (R)

- `futo-notes-core` `vault_key.rs`: `wrap_unwrap_with_recovery_key_round_trip`;
  `recovery_primary_serializes_as_hkdf_sha256_only` (exact JSON `{"kdf":"hkdf-sha256"}`, no
  `iterations`, no `recovery_*`); `pbkdf2_and_argon2id_key_kdf_bytes_are_unchanged` (golden JSON for
  both, guarding the `iterations` serde change); `unwrap_with_recovery_key_reads_a_legacy_envelope`;
  `recovery_envelope_as_primary_moves_the_bytes_and_still_opens`;
  `opens_with_recovery_key_is_false_for_a_bare_password_envelope`.
- `recovery_key.rs`: `group_matches_after_normalization` (lowercase, `O`/`I`/`L` aliases, surrounding
  spaces), `group_rejects_a_neighbouring_group`.
- `hosted/tests/`: a `DeviceSecrets`-style store test that `forget_vault` deletes the pending record
  (extend `tests/forget_vault.rs`).

### Hosted scenarios against the stub and the real stack (R)

`crates/futo-notes-sync/tests/hosted_setup.rs` list and `hosted_stack.rs:59-89`; scenarios in
`tests/hosted_scenarios/`. `VAULT_PASSWORD`, `NEW_VAULT_PASSWORD`, `THIRD_VAULT_PASSWORD` go. Add a
helper `confirm_saved(setup) -> String` in `mod.rs` (reads `recovery_key_to_save`, types its group,
returns the key). `a_vault_and_a_new_device` (`mod.rs:390-405`) creates, confirms, and returns the
recovery key alongside the devices; `regional.rs` `first_device` / `second_device` (`:43-63`) and
`stub_no_region_is_its_own_error` (`:257`) create without a password and unlock the second device by
recovery key; `account_lifecycle.rs:217` and `pairing.rs` `a_vault_and_a_device_to_pair` (`:334`)
likewise. No stub change: it already enforces the server's rules (`hosted_stub/mod.rs:293-339`).

| Scenario | Change |
|---|---|
| `a_fresh_account_creates_a_vault` | `create_vault()`; step is `SaveRecoveryKey`; key is 7×4; confirm; step `Ready`; stored key material is exactly `key_kdf {"kdf":"hkdf-sha256"}` with no `recovery_*`; pending record gone after confirm. Replace the "password never reached the secret store" assertion. |
| `the_recovery_key_cannot_be_asked_for_twice` | → `the_recovery_key_is_shown_until_confirmed_and_never_after`: same key and group from a reopened setup before confirm; `None` after; second `create_vault` still `VaultAlreadyExists`. |
| `quitting_mid_wizard_resumes_at_the_right_step` | after create: reopened → `SaveRecoveryKey` (same key); confirm; reopened → `Ready`; forgotten key → `Unlock { has_recovery_key: true }`. |
| `a_short_vault_password_is_refused_before_anything_is_written` | delete |
| `a_second_device_unlocks_with_the_vault_password` | delete |
| `a_second_device_unlocks_with_the_recovery_key` | keep; lands `Ready`, not `SaveRecoveryKey` |
| `a_new_vault_password_replaces_the_old_one` | delete |
| `changing_the_vault_password_keeps_the_recovery_key_working` | delete |
| `a_new_recovery_key_invalidates_the_old_one` | rewrite: `new_recovery_key()` → step `SaveRecoveryKey` with `replaces_old: true` → confirm; old key `WrongRecoveryKey`, new key opens |
| `a_stale_key_revision_is_refused_and_clears_on_retry` | merge into `a_stale_recovery_key_revision_is_refused` (both now exercise `new_recovery_key`); the refused device's pending record is gone |
| `a_locked_device_cannot_change_the_vault_password` | → `a_locked_device_cannot_issue_a_new_recovery_key` (`VaultLocked`, nothing written) |
| `changing_the_vault_password_leaves_another_device_untouched` / `…_syncing` | → `a_new_recovery_key_leaves_another_device_untouched` / `…_syncing` |
| pairing scenarios | keep; set-up by recovery key instead of password |
| new `a_killed_create_resumes_on_the_save_screen` | create's PUT lands, vault key not kept (simulate by deleting the held key after `create_vault`, keeping the pending record) → reopened `current_step` keeps the key and answers `SaveRecoveryKey` |
| new `a_pending_key_replaced_elsewhere_is_dropped` | device A issues, does not confirm; device B issues; A's next step is `Ready` and A's record is gone |
| new `a_legacy_vault_unlocks_by_its_recovery_key_and_is_moved` | PUT legacy material by hand (`as_account_with_body`, `pairing.rs:373`): dummy Argon2id primary + a real recovery envelope built with `RecoveryKey::derive_wrap_key` + `aes_gcm_encrypt`; `Unlock { has_recovery_key: true }`; unlock by recovery key; `current_step` → `Ready`; stored material now `hkdf-sha256` primary equal to the old envelope's bytes, no `recovery_*`; the same recovery key opens it from a fresh device |
| new `a_legacy_vault_without_a_recovery_key_offers_only_pairing` | `Unlock { has_recovery_key: false }`; `unlock_with_recovery_key` → `NoRecoveryKey`; pairing from a device holding the key works |
| new `an_unlocked_device_gives_a_bare_password_vault_a_recovery_key` | legacy without envelope, device holding the key: `current_step` → `SaveRecoveryKey` with `replaces_old: false`; after confirm the stored material is `hkdf-sha256` and opens with that key |
| new `a_lapsed_legacy_vault_still_reaches_ready` | lapse the account (`lapse`, `mod.rs:276`); `current_step` is `Ready` and the stored material is unchanged |
| new `confirming_the_wrong_group_keeps_the_key` | `RecoveryKeyConfirmMismatch`; record still there; right group then succeeds |
| new `signing_out_forgets_an_unsaved_recovery_key` | extend `signing_out_forgets_the_key_the_token_and_the_live_state` |

FFI: delete `the_minimum_vault_password_length_comes_from_the_engine`; add a test that
`SetupStep::SaveRecoveryKey` and `Unlock { has_recovery_key }` map through `From`.

### Desktop (D)

Vitest: rewrite the tests listed in section 7 (create screen with no field; key screen Continue always
enabled; confirm screen calls `confirmRecoveryKeySaved` and shows the mismatch error; unlock has two
doors and the `noRecoveryKey` line when `hasRecoveryKey` is false; account card has no change-password
button; boot opens sync settings when `hasUnsavedRecoveryKey`).

`tests/cross-platform-sync/` (real desktop app against the server's hosted test stack):

| Scenario (registry name) | Change |
|---|---|
| `hosted no vault shape reaches a first sync` | no password; assert key shape; the hook confirms |
| `hosted vault exists unlocks by vault password` | delete (`hosted-sync-scenarios.mjs:71`, registry `:253`) |
| `hosted vault exists unlocks by recovery key` | drop `vaultPassword: undefined` (`:110-115`) |
| `hosted pairing between two desktop instances` | unchanged apart from A's create |
| `hostedLapsedSubscriptionPausesWritesAndKeepsReads` (`:164`), `hostedRevokingADeviceSignsItOut` (`:308`), `hostedRestartSyncsAtLaunchWithoutOpeningSettings` (`:373`, `:402`) | B unlocks with `door: 'recoveryKey'` and A's key |
| new `hosted unsaved recovery key returns after a restart` | create with `stopAtStep: 'saveRecoveryKey'`, restart the app, assert the step and the same key, confirm, first sync runs |

### iOS (I) and Android (A)

Model tests over the stand-in client: create → `saveRecoveryKey` → confirm → `account` and connect
fires once; wrong group shows the error and stays; `unlock(hasRecoveryKey: false)` hides the
recovery door; new recovery key → save screen with the replaced line → confirm → account. Android
keeps and adapts `HostedSetupConnectTest` (`:40` door loop without `"vaultPassword"`, `:65`).
Device QA (`docs/qa/hosted-sync-{ios,android}.md`): create, kill on the confirm screen, relaunch lands
on the key screen; unlock by recovery key; pairing.

No puppet story files exist for hosted in `tests/`; only the verb docs and allowlists change.

---

## 10. Work split

Order: **R** first and merged. Then **D**, **I**, **A** in parallel from R's merge. **S** adds new
catalog keys at the start of the parallel phase and removes old keys and edits specs after D, I and
A merge.

### R — Rust engine, FFI, scenarios

Owns: `crates/futo-notes-core/src/e2ee/{vault_key.rs,mod.rs,recovery_key.rs,password_key.rs}`,
`crates/futo-notes-core/AGENTS.md`; `crates/futo-notes-sync/src/hosted/**`,
`crates/futo-notes-sync/src/lib.rs`, doc lines in `server/account.rs` and `session/connect.rs`;
`crates/futo-notes-sync/tests/{hosted_setup.rs,hosted_stack.rs,hosted_scenarios/**}`; the test
`VaultSecrets` impls under `crates/futo-notes-sync/src/` (they get the defaults; the scenario store in
`tests/hosted_scenarios/mod.rs:119-219` implements the new methods);
`crates/futo-notes-ffi/src/{lib.rs,sync/mod.rs,sync/hosted.rs,sync/hosted/**}`.
Verify: `just check` and the hosted integration run (`just test-sync-integration`; with an unreleased
server, `FUTO_NOTES_E2EE_SERVER_REPO=<checkout> FUTO_NOTES_E2EE_SERVER_STANDIN=1`, ADR 0003
Consequences). After R merges, iOS and Android do not compile until I and A implement the three new
`VaultSecretStore` methods and drop the removed calls — expected.

### D — desktop

Owns: `apps/tauri/src-tauri/src/sync/{hosted_commands.rs,hosted_commands/**,frontend_contract/**,password_store.rs}`,
`apps/tauri/src-tauri/src/application.rs`, `apps/tauri/AGENTS.md`; `src/features/settings/**hosted**`
(listed in section 7), `src/features/sync/{hostedSyncErrors.ts,hostedSession.ts,testHostedSync.ts,testHostedSync.test.ts,vaultPasswordStrength.ts,syncContract.generated.ts}`,
`src/lib/platform/tauri/hostedSync.ts`; `tests/cross-platform-sync/{hosted-sync-helpers.mjs,hosted-sync-scenarios.mjs,scenario-registry.mjs}`;
`scripts/puppet-controls-allowlist/desktop.json`.

### I — iOS

Owns: `apps/ios/Sources/Sync/Hosted/**`, `apps/ios/Sources/App/FutoNotesApp.swift` (cold-start
check), `apps/ios/Tests/Sync/Hosted/**`, `scripts/puppet-controls-allowlist/ios.json`,
`docs/qa/hosted-sync-ios.md`.

### A — Android

Owns: `apps/android/app/src/main/java/com/futo/notes/sync/hosted/**`,
`apps/android/app/src/main/java/com/futo/notes/ui/hosted/**`,
`apps/android/app/src/main/java/com/futo/notes/MainActivityVault.kt` (cold-start check),
`apps/android/app/src/main/AndroidManifest.xml` (comment), `apps/android/app/src/test/java/com/futo/notes/sync/hosted/**`,
`scripts/puppet-controls-allowlist/android.json`, `docs/qa/hosted-sync-android.md`.

### S — specs, ADR, catalogs, server docs

Owns: `languages/*.json`; `docs/spec/sync/hosted-sync/{sign-in-wizard-and-vault-password.md,unlock-doors-and-qr-pairing.md,starting-and-resuming-sync.md}`
and `docs/spec/sync/hosted-sync.md:25` (the index title), `docs/spec/settings/tauri-shell.md:146`
("subscribe / vault-password / recovery-key / unlock steps"); a new ADR (next free number, 0015 on
this branch) "Hosted vaults have no password", superseding ADR 0003 decisions 5 (fallback), 6 (no
type-back), 7 (vault password rules), 10 (change vault password) and 11 (step list), and ADR 0014
decisions 7 and 11 — with a one-line amendment note at each; `.claude/skills/puppet/references/commands/verb-map.md`;
`docs/plan/hosted-sync-regional.md:203-206`; in the server repo, the `docs/openapi-hosted.yaml`
description edits from section 1 (separate commit there).

Spec content S must write: the step list (`SaveRecoveryKey`, `Unlock { has_recovery_key }`), "the
recovery key is shown until confirmed by typing one group back, then never again", where the pending
record lives and that it survives a restart, the two-door unlock and the legacy line, the legacy
rewrite rule, the camera fallback wording, and removal of the stale "does not start a cycle yet"
sentences (section 8). Rename `sign-in-wizard-and-vault-password.md` to
`sign-in-wizard-and-recovery-key.md` and fix links to it (`hosted-sync.md:25` and any `→` pointers
found by grep).

### Files two packages touch

- `languages/en.json` and the five other catalogs: D, I and A **read** new keys; only S edits.
  S lands the additions first (so the shells can reference them) and the deletions last (so no shell
  breaks on a missing key mid-flight). If `test:localization-audit` fails on keys that are present
  but not yet used, S lands additions together with the first shell that uses them.
- `scripts/drift-registry/hosted-sync-shell-presentation.json`: D removes `:24-25`, I removes
  `:44-45`, A removes `:64`, `:78`. Three small edits to one file; merge serially. If the drift
  check fails when one mirror is gone but others remain, the first of D/I/A to merge removes the
  whole vault-password-strength entry and the other two just delete their files.
- `docs/spec/sync/hosted-sync/*.md`: S only. D, I and A report the exact file names they created
  (e.g. `CreateVaultStep.svelte`, `CreateVaultStepView.swift`, `CreateVaultStep.kt`) for S's `→`
  pointers.
- The generated UniFFI bindings are gitignored; nobody commits them.

---

