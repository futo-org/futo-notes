# Drop the vault passphrase: what gets deleted

Part of the design in [`../drop-vault-passphrase.md`](../drop-vault-passphrase.md). The
product-owner amendments there override this part where they disagree.

## 7. What gets deleted

**Do not touch self-hosted.** It also calls its password a "vault password". Keep:
`src/features/settings/SyncSettingsSection.svelte` (field labelled `sync.vaultPassword`, `:113-125`),
`createSyncSettings.svelte.ts`, `syncServiceE2ee.ts` `connectE2ee` / `reauthenticateE2ee`,
`syncCredentialStore.ts`, `syncSessionState.ts`, `shared/state/appState.ts`, Tauri
`tauri_commands.rs` `e2ee_connect`, `password_store.rs` `e2ee_password_*` and
`delete_sync_password`; iOS `SelfHostedSyncSections.swift`, `Keychain.swift` `syncPassword`,
`SyncManager+Connect.swift` `connectAndSync`, `KeychainVaultSecretStore.swift`
`deleteSyncPassword`; Android `SelfHostedSyncSections.kt`, `SecureStore.kt`
`storePassword/loadPassword/clearPassword`, `SyncManagerConnect.kt` `connectAndSync`,
`KeystoreVaultSecretStore.kt` `deleteSyncPassword`; core `unwrap_vault_key`, `wrap_vault_key`,
`derive_password_key`, `derive_argon2id_key`; sync `session/connect.rs`, `lib.rs`
`authenticate` / `unlock_with_password` / `connect`; catalog keys `sync.password`,
`sync.passwordHelp`, `sync.forgetPassword`, `sync.vaultPassword`, `sync.serverPasswordPlaceholder`,
`sync.restartPasswordPlaceholder`, `sync.passwordSaved*`, `sync.confirmations.forgetPassword*`,
`sync.errors.forgetPasswordFailed`; spec `docs/spec/settings/tauri-shell.md:132,141`.

### Rust core and engine (package R)

- `e2ee/vault_key.rs`: `wrap_vault_key_argon2id`, `set_recovery_envelope`, and their tests
  (`argon2id_wrap_unwrap_round_trip`, `argon2id_unwrap_rejects_wrong_password`; keep the PBKDF2 and
  pinned-envelope tests, and keep or rewrite any Argon2id *unwrap* known-answer test as a direct
  test of the kept branch).
- `hosted/vault.rs`: `MIN_VAULT_PASSWORD_CHARS`, `unlock_with_vault_password`, the password half of
  `create_vault`; module doc `:1-7`.
- `hosted/vault/rewrap.rs`: `change_vault_password`.
- `hosted/error.rs`: `VaultPasswordTooShort`, `WrongVaultPassword`.
- Doc comments only: `hosted/secrets.rs:8-10`, `hosted/vault/session.rs:10-12`,
  `server/account.rs:114`, `session/connect.rs:133`, `lib.rs` (`MIN_VAULT_PASSWORD_CHARS`
  re-export, `:30`), `crates/futo-notes-core/AGENTS.md:13` ("vault-key wrapping under a vault
  password or a recovery key" → "under a recovery key (hosted) or a password (self-hosted)").
- FFI: `min_vault_password_length` (`types.rs:41`, `sync/mod.rs:18`, `lib.rs:49`),
  `unlock_with_vault_password`, `change_vault_password`, the two error variants, the FFI test.
- Tests in `crates/futo-notes-sync/tests/hosted_scenarios/` (section 9).

### Desktop (package D)

- Tauri: the four commands in section 4 and their `application.rs` registrations; error variants in
  `frontend_contract/hosted_error.rs`.
- `src/features/settings/hosted/VaultPasswordStep.svelte` — whole file (verbs `CreateVault`,
  `ChangeVaultPassword`, `CancelVaultPasswordChange`). Replaced by a new `CreateVaultStep.svelte`
  (title, body, button, verb `CreateVault {}`).
- `src/features/sync/vaultPasswordStrength.ts` — whole file, and its line in
  `scripts/drift-registry/hosted-sync-shell-presentation.json:24-25`.
- `src/lib/platform/tauri/hostedSync.ts`: `minVaultPasswordLength` (`:178`),
  `unlockWithVaultPassword` (`:193`), `changeVaultPassword` (`:211`); `createHostedVault` (`:189`)
  and `newRecoveryKey` (`:222`) lose their argument / return value; add `recoveryKeyToSave`,
  `confirmRecoveryKeySaved`, `hasUnsavedRecoveryKey`.
- `src/features/settings/createHostedSyncSettings.svelte.ts`: `minVaultPasswordLength` (`:71`,
  `:140`), `recoveryKeySaved` (`:72`), `unlockDoor` default (`:73` → `'scan'`),
  `createVault(vaultPassword)` (`:209-216`), `continueAfterRecoveryKey` (`:238-243`),
  `unlockWithPassword` (`:245-250`), `beginChangeVaultPassword` / `changeVaultPassword`
  (`:273-292`), `newRecoveryKey` (`:298-305`) — rework the last two so the recovery key is read from
  Rust, never held as `#recoveryKey`.
- `src/features/settings/hostedSyncScreens.ts`: `'changeVaultPassword'` screen (`:32-43`), `UnlockDoor`
  (`:46` → `'scan' | 'recoveryKey'`), `SCREEN_FOR_STEP` (`:68-76`: add `saveRecoveryKey →
  'recoveryKey'`), interface members `:107`, `:127`, `:132`, `:139-140`.
- `HostedSyncSettingsSection.svelte`: `:37`, `:230-236` (render `CreateVaultStep`), `:237-246`
  (delete), `:258-270` (`onvaultpassword`), `:279` (`onchangevaultpassword`).
- `hosted/UnlockStep.svelte`: password door (`:42`, `:47`, `:54-58`, `:73-89`, `:116-139`); add the
  `noRecoveryKey` line.
- `hosted/RecoveryKeyStep.svelte`: checkbox `:87-94`, `disabled` `:100`, verb `SetRecoveryKeySaved`
  `:39`, the 409 in `ContinueRecoveryKey` `:45-49`; add the confirm phase and verbs.
- `hosted/HostedAccountCard.svelte`: `onchangevaultpassword` (`:21`, `:35`), verb
  `OpenVaultPasswordChange` (`:69`), button and comment (`:145-157`).
- `src/features/sync/hostedSyncErrors.ts`: `vaultPasswordTooShort` (`:65-69`), `wrongVaultPassword`
  (`:70-71`); add `recoveryKeyConfirmMismatch`.
- Tests: `HostedSyncSettingsSection.svelte.test.ts` (`:57-84`, `:207`, `:218`, `:230`, `:241-260`),
  `createHostedSyncSettings.test.ts` (`:22`, `:47-49`), `createHostedSyncSettings.session.test.ts:13`,
  `testHostedSync.test.ts` (`:36-38`, `:123-134`, `:246-250`, `:263`, `:296-305`, `:338`).
- Test hook and scenarios: `src/features/sync/testHostedSync.ts` (`:68-91`, `:283-305`),
  `tests/cross-platform-sync/hosted-sync-helpers.mjs` (`HOSTED_VAULT_PASSWORD` `:30`,
  `hostedConnect` `:41-50`), `hosted-sync-scenarios.mjs`, `scenario-registry.mjs` (section 9),
  `apps/tauri/AGENTS.md:85` (hook signature).
- `scripts/puppet-controls-allowlist/desktop.json:75-77, :126, :137`.
- Comment-only: `apps/tauri/src-tauri/Cargo.toml:63` is about the self-hosted password; leave it.

### iOS (package I) — paths under `apps/ios/`

- `Sources/Sync/Hosted/VaultPasswordStepView.swift` — whole file (IDs `hosted-vault-password*`,
  verbs). Replaced by `CreateVaultStepView.swift`.
- `Sources/Sync/Hosted/VaultPasswordStrength.swift` — whole file, and
  `scripts/drift-registry/hosted-sync-shell-presentation.json:44-45`.
- `HostedSetupModel.swift`: `minimumVaultPasswordLength` (`:42-44`, `:200`), `unlockDoor` default
  (`:74` → `.scan`), `connectEffect` doc (`:92-101`), `.changeVaultPassword` in `settingUp`
  (`:185`), `createVault(vaultPassword:)` (`:205-212`), `readStep` switch (`:265-311`: add
  `.saveRecoveryKey`, `.unlock(hasRecoveryKey:)`).
- `HostedSetupModel+VaultSecrets.swift`: `beginChangeVaultPassword` (`:7-10`),
  `changeVaultPassword` (`:19-25`), `backToAccount` (`:39-41`, only used by the change cancel),
  `unlockWithPassword` (`:61-66`); rework `newRecoveryKey` (`:29-36`) and
  `continueAfterRecoveryKey` (`:54-59`).
- `HostedSetupState.swift`: `HostedScreen.changeVaultPassword` (`:25`), `UnlockDoor.vaultPassword`
  (`:37`), docs `:9-11`.
- `UnlockStepView.swift`: `onVaultPassword` (`:15`), `vaultPassword` state (`:21`), password case
  (`:50-63`), submit branch (`:104-105`), method map (`:115-117`), verbs (`:123-154`).
- `RecoveryKeyStepView.swift`: the `Toggle` (`:73-77`), Continue's `.disabled` (`:79-83`), verb
  `SetRecoveryKeySaved` (`:85-108`); add the confirm phase.
- `HostedSyncSections.swift`: `:252-258`, `:259-268` (delete), `:289`, `:304`.
- `HostedAccountCardView.swift`: `onChangeVaultPassword` (`:25`), button (`:97-105`), verb
  `OpenVaultPasswordChange` (`:210-215`).
- `HostedSyncErrors.swift`: `:65-71`; add `.RecoveryKeyConfirmMismatch`.
- `KeychainVaultSecretStore.swift`: implement the three pending-recovery-key methods; doc `:9-10`.
- Comments: `PairingScannerView.swift:5-9`, `ScanAnotherDeviceView.swift:9-11`,
  `Tests/Sync/Hosted/PairingCodeTests.swift:58`.
- Tests: `Tests/Sync/Hosted/StandInHostedSetupClient.swift` (`:175-180`, `:215-226`, `:272-285`; add
  the new protocol methods).
- `scripts/puppet-controls-allowlist/ios.json:43-46, :83`; `docs/qa/hosted-sync-ios.md` steps
  (`:103-113`, `:180-186`, `:218`, `:266`).

### Android (package A) — paths under `apps/android/app/src/`

- `main/java/com/futo/notes/ui/hosted/VaultPasswordStep.kt` — whole file. Replaced by
  `CreateVaultStep.kt`.
- `main/java/com/futo/notes/sync/hosted/VaultPasswordStrength.kt` and
  `test/java/com/futo/notes/sync/hosted/VaultPasswordStrengthTest.kt` — whole files; drift-registry
  entry `:64`, `:78`.
- `sync/hosted/HostedSetupModel.kt`: import `:32`, `readMinimumVaultPasswordLength` (`:133-135`,
  `:312`), `minimumVaultPasswordLength` (`:210`), `unlockDoor` default (`:249` → `SCAN`), `settingUp`
  (`:320-326`), `connectEffect` KDoc (`:66-77`), `readStep` `when` (`:337-374`: add
  `SaveRecoveryKey`, `Unlock(hasRecoveryKey)`).
- `sync/hosted/HostedSetupVault.kt`: `createVault(vaultPassword)` (`:6`), `beginChangeVaultPassword`
  (`:18`), `changeVaultPassword` (`:32`), `backToAccount` (`:50`), `unlockWithPassword` (`:71`);
  rework `newRecoveryKey` (`:42`), `continueAfterRecoveryKey` (`:64`).
- `sync/hosted/HostedSetupStates.kt`: `CHANGE_VAULT_PASSWORD` (`:29`, KDoc `:8-17`),
  `UnlockDoor.VAULT_PASSWORD` (`:43`).
- `sync/hosted/HostedSyncErrors.kt`: `:45-50`; add `RecoveryKeyConfirmMismatch`.
- `ui/hosted/UnlockStep.kt`: `onVaultPassword` (`:56`), state (`:65`), method map (`:226`), verbs
  (`:73-97`), password field (`:135-157`), controls list (`:87`).
- `ui/hosted/RecoveryKeyStep.kt`: `Checkbox` (`:164`), `enabled = saved && !busy` (`:173`), verbs
  `SetRecoveryKeySaved` (`:77`) and the 409 in `ContinueRecoveryKey` (`:85`), KDoc `:38-44`; model
  field `recoveryKeySaved` (`HostedSetupModel.kt:242`), wiring `HostedSyncSections.kt:297`.
- `ui/hosted/HostedSyncSections.kt`: imports `:81-93`, `:276-281`, `:284-290` (delete), `:311`,
  `:329`, comment `:376-378`.
- `ui/hosted/HostedAccountCard.kt`: `onChangeVaultPassword` (`:57`), verb `OpenVaultPasswordChange`
  (`:107`), comment and button (`:191-204`).
- `ui/hosted/ScanAnotherDeviceScreen.kt` KDoc `:73-75`; `main/AndroidManifest.xml:26` comment.
- `sync/hosted/KeystoreVaultSecretStore.kt`: implement the three pending-recovery-key methods.
- Tests: `HostedSetupStandIns.kt` (`:141-149`, `:175-207`, `:437`, `:465`), `HostedSetupModelTest.kt`
  (`:29-71`, `:220-244`), `HostedSetupAccountTest.kt` (`:125-138`, change-password tests `:146`,
  `:160`, `:177`, `:200`), `HostedSetupConnectTest.kt` (`:40-51`, `:65-73`, `:124`),
  `HostedPairingTest.kt:119-133`, `HostedSyncErrorsTest.kt` (`:85`, `:111-112`).
- `scripts/puppet-controls-allowlist/android.json:39-42, :80-81`; `docs/qa/hosted-sync-android.md`
  steps (`:83-91`, `:179`, `:217`).

### Catalogs, specs, docs (package S)

- `languages/*.json` (en, de, es, fr, ko, zh-Hans): delete `sync.hosted.vaultPassword.*`
  (en `:749-772`), `sync.hosted.unlock.doors.vaultPassword` (`:795`), `.vaultPasswordLabel`,
  `.vaultPasswordPlaceholder` (`:799-800`), `sync.hosted.account.changeVaultPassword` (`:880`),
  `sync.hosted.errors.vaultPasswordTooShort` (`:942`), `.wrongVaultPassword` (`:943`),
  `sync.hosted.recoveryKey.confirmSaved` (`:786`); reword and add per section 6. Keep
  `sync.vaultPassword` (`:650`, self-hosted).
- Specs: section 10, package S.
- `.claude/skills/puppet/references/commands/verb-map.md:87-97`; `docs/plan/hosted-sync-regional.md:203-206`
  (verb list); `.claude/agents/translator.md` and `.claude/skills/verify/references/desktop.md:179`
  only if they describe the hosted password (check; the latter is about debug-build keyring and may
  be self-hosted).

---

