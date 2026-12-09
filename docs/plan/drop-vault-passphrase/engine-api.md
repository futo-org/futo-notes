# Drop the vault passphrase: Rust engine API

Part of the design in [`../drop-vault-passphrase.md`](../drop-vault-passphrase.md). The
product-owner amendments there override this part where they disagree.

## 4. Rust engine API after the change

### `futo-notes-core` (`crates/futo-notes-core/src/e2ee/`)

`vault_key.rs`:

| Item | Change |
|---|---|
| `wrap_vault_key_argon2id(vault_key, password) -> Result<KeyMaterial>` (`:111-133`) | **Remove.** Only hosted creation and change-password called it. |
| `KeyMaterial::set_recovery_envelope(&mut self, vault_key, recovery_key)` (`:135-151`) | **Remove.** New clients never write `recovery_*`. |
| new `wrap_vault_key_with_recovery_key(vault_key: &[u8; KEY_BYTES], recovery_key: &RecoveryKey) -> Result<KeyMaterial, E2eeError>` | **Add.** Primary slot: fresh salt, `key_kdf = KeyKdf::hkdf_sha256()`, no recovery fields, `key_updated_at: None`. |
| new `KeyKdf::hkdf_sha256() -> KeyKdf` | **Add.** `{kdf: "hkdf-sha256", iterations: 0, hash: None, memory_kib: None, parallelism: None}`; serializes as `{"kdf":"hkdf-sha256"}`. |
| `KeyKdf.iterations` | `#[serde(default, skip_serializing_if = "is_zero")]` (section 1). |
| `unwrap_vault_key_with_recovery_key(recovery_key, material)` (`:154-177`) | **Same signature, new body:** if `material.key_kdf.kdf == "hkdf-sha256"` unwrap the primary slot; else if a complete recovery envelope exists unwrap it; else `E2eeError::NoRecoveryEnvelope`. Decrypt failure stays `BadRecoveryKey`. |
| new `KeyMaterial::opens_with_recovery_key(&self) -> bool` | **Add.** Primary is `hkdf-sha256`, or a complete recovery envelope exists. Feeds `Unlock { has_recovery_key }`. |
| new `KeyMaterial::is_legacy_password_envelope(&self) -> bool` | **Add.** Primary `kdf != "hkdf-sha256"`. Used only by hosted. |
| new `KeyMaterial::recovery_envelope_as_primary(&self) -> Option<KeyMaterial>` | **Add.** The legacy move: `recovery_key_salt/kdf/encrypted_vault_key` → primary, recovery fields `None`, `key_updated_at: None`. `None` when there is no complete envelope. |
| `unwrap_vault_key(password, material)` (`:179-206`) | **Keep as is, including its Argon2id branch.** It is the self-hosted unlock (`crates/futo-notes-sync/src/session/connect.rs:82`); removing a KDF it accepts would change what self-hosted opens. |
| `wrap_vault_key(password)` (PBKDF2) | Keep (self-hosted, `session/connect.rs:36`). |
| `RecoveryKdf` | Keep (parses legacy `recovery_key_kdf`). |

`password_key.rs`: keep `derive_argon2id_key` and the `ARGON2ID_*` constants (still used by the
kept unwrap branch); fix the doc on `:12-15` to say they are read only to open legacy material.
The `argon2` dependency stays. `mod.rs:27-30`: drop the `wrap_vault_key_argon2id` export, add the
new ones. `recovery_key.rs`: add `group` / `group_matches` (section 3); change the doc on `:29-30`
("the third door … alongside the vault password") to "one of the two doors into a hosted vault".

### `futo-notes-sync` hosted engine (`crates/futo-notes-sync/src/hosted/`)

`SetupStep` (`vault.rs:42-67`) becomes:

```rust
pub enum SetupStep {
    SignIn,
    PendingDeletion { purge_at: String },
    ChooseRegion,
    Subscribe,
    /// Signed in and entitled, no vault yet: one button, "Create vault".
    CreateVault,
    /// This device holds a recovery key the person has not yet confirmed saving.
    /// The key itself is read with `recovery_key_to_save`, never carried here,
    /// so a logged step cannot leak it.
    SaveRecoveryKey,
    /// The vault exists and this device does not hold its key.
    Unlock { has_recovery_key: bool },
    Ready,
}
```

`MIN_VAULT_PASSWORD_CHARS` (`vault.rs:32-35`, re-exported `hosted/mod.rs:52`, `lib.rs:30`):
**remove.**

New record, re-exported from `hosted/mod.rs` and `lib.rs`:

```rust
/// What the save screen shows. Debug is hand-written and redacts `recovery_key`.
pub struct RecoveryKeyToSave {
    pub recovery_key: String,   // "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
    pub replaces_old: bool,     // true after "New recovery key": shows the "replaced" line
    pub confirm_group: u32,     // 1..=7, the group the person must type back
}
```

Public functions on `HostedSetup`:

| Function | Change |
|---|---|
| `current_step(&self) -> Result<SetupStep, HostedError>` (`vault.rs:85`) | Same signature; new algorithm below. |
| `create_vault(&self, vault_password: &str) -> Result<String, HostedError>` (`vault.rs:133`) | **→ `create_vault(&self) -> Result<(), HostedError>`.** The key is read afterwards through `current_step` → `SaveRecoveryKey` → `recovery_key_to_save`. |
| `unlock_with_vault_password(&self, &str)` (`vault.rs:169`) | **Remove.** |
| `unlock_with_recovery_key(&self, typed: &str) -> Result<(), HostedError>` (`vault.rs:189`) | Unchanged signature; reads primary-or-envelope through the new core unwrap. |
| `change_vault_password(&self, &str)` (`vault/rewrap.rs:20`) | **Remove.** |
| `new_recovery_key(&self) -> Result<String, HostedError>` (`vault/rewrap.rs:48`) | **→ `new_recovery_key(&self) -> Result<(), HostedError>`.** Same rotation guard; writes a fresh primary instead of cloning `known` and replacing the envelope. |
| new `recovery_key_to_save(&self) -> Result<Option<RecoveryKeyToSave>, HostedError>` | **Add.** Local secret-store read, no network. |
| new `confirm_recovery_key_saved(&self, typed_group: &str) -> Result<(), HostedError>` | **Add.** `HostedError::RecoveryKeyConfirmMismatch` when wrong; deletes the pending record when right; `Ok(())` when there is nothing pending (idempotent). |
| new `has_unsaved_recovery_key(&self) -> Result<bool, HostedError>` | **Add.** Local read for cold start, like `has_saved_vault`; returns no secret. |
| `sign_out`, `forget_vault` (`vault/session.rs:204`, `:243`) | Same signature; `forget_everything` (`:247-285`) also calls `delete_pending_recovery_key`. |
| `connect_sync`, `has_saved_vault`, `holds_vault`, pairing functions | Unchanged. Fix the doc on `session.rs:10-12` (three doors → two). |

`rewrap` (`vault/rewrap.rs:69`, private) stays as the guarded-rotation primitive. Rename the file
to `vault/recovery.rs` only if the implementer wants; not required.

`HostedError` (`hosted/error.rs`):

- **Remove** `VaultPasswordTooShort { minimum }` (`:112-114`) and `WrongVaultPassword` (`:115-118`).
- **Add** `RecoveryKeyConfirmMismatch` — `#[error("that is not what your recovery key says")]`.
- Keep `RecoveryKeyFormat`, `RecoveryKeyTypo`, `WrongRecoveryKey`, `NoRecoveryKey`,
  `VaultKeyChangedElsewhere` (still returned by `new_recovery_key` on a stale revision), `VaultLocked`,
  `VaultAlreadyExists`, `NoVault`, `NotEntitled`.

`VaultSecrets` (`hosted/secrets.rs:45-161`) gains, with these defaults:

```rust
/// A recovery key this device issued and the person has not yet confirmed saving,
/// as one opaque string the engine wrote. Lives beside the vault key.
fn pending_recovery_key(&self) -> Result<Option<String>, String> { Ok(None) }
fn set_pending_recovery_key(&self, _pending: &str) -> Result<(), String> {
    Err("this build cannot keep a recovery key to save".into())
}
fn delete_pending_recovery_key(&self) -> Result<(), String> { Ok(()) }
```

The default `set_` refuses so a shell that forgot to implement it fails `create_vault` before
anything is written, instead of silently losing the key. Update the module doc (`secrets.rs:3-10`).

The pending record is engine-private JSON, e.g.
`{"key":"XXXX-…-XXXX","group":3,"replaces_old":false}`. Shells store and return it verbatim.

#### `create_vault()` — order matters

1. Refuse if the vault has key material (`VaultAlreadyExists`), as today.
2. Off the runtime: generate vault key `K`, recovery key `R`, `confirm_group` uniformly in 1..=7,
   material `M = wrap_vault_key_with_recovery_key(&K, &R)`.
3. **Write the pending record first** (`set_pending_recovery_key`). Do not write `K` yet.
4. `put_key_material(M)` (claim). If the stored `encrypted_vault_key` is not ours:
   delete the pending record, return `VaultAlreadyExists`. If the PUT fails with an answer
   (4xx/5xx), delete the pending record and return the error. If it fails in transport (the write
   may have landed), leave the pending record and return the error.
5. `keep(K)` (vault account, vault key, session token — `vault/key_material.rs:92-108`).

Why this order: today `keep` runs after the PUT (`vault.rs:159-164`), so a kill between them
leaves a vault on the server that no device and no person can open. With the pending record
written first, that kill is recoverable: the next `current_step` finds key material it can open
with the stored `R`, unwraps `K` from it, keeps it, and shows the save screen. The vault key is
never stored before the server holds a wrapping of it, so `has_saved_vault` cannot start a sync
with a key that is not the vault's.

#### `new_recovery_key()`

1. Needs the held vault key (`VaultLocked` otherwise) and the last-read material, as `rewrap` does.
2. Generate `R`, `confirm_group`; write the pending record with `replaces_old: true`.
3. `rewrap` with `M = wrap_vault_key_with_recovery_key(&K, &R)`. On `Stale`: delete the pending
   record, return `VaultKeyChangedElsewhere` (the adopted current material makes the next press
   land, as today). On an answered error: delete the pending record. On a transport error: leave it.
4. `Ok(())`.

The legacy no-envelope upgrade calls the same internals with `replaces_old: false`.

#### `current_step()` — new tail after the vault material is read

Everything up to reading key material stays (`vault.rs:85-102`). Then:

```
material = key_material(collection)
None        -> Subscribe or CreateVault exactly as today. A leftover pending record is
               left alone; create_vault overwrites it.
Some(m)     ->
  if pending record p exists:
      match unwrap_vault_key_with_recovery_key(p.key, m):
          Ok(k)  -> if held vault key != Some(k): keep(k)        // finishes a killed create
                    return SaveRecoveryKey
          Err(_) -> delete pending record                         // replaced elsewhere, or never landed
  if this device holds no vault key:
      return Unlock { has_recovery_key: m.opens_with_recovery_key() }
  if m.is_legacy_password_envelope():                             // section 2, best effort
      if let Some(moved) = m.recovery_envelope_as_primary(): rewrap to `moved`, ignore errors
      else: issue a recovery key (replaces_old: false); on Ok return SaveRecoveryKey; ignore errors
  return Ready
```

The step is still computed from facts (server material, secret store), never from a stored
wizard position. The pending record is a device fact, like the vault key.

### FFI (`crates/futo-notes-ffi/src/`)

`sync/hosted.rs` (`HostedSetupClient`):

| Today | After |
|---|---|
| `create_vault(self, vault_password: String) -> Result<String, HostedError>` (`:229`) | `create_vault(self: Arc<Self>) -> Result<(), HostedError>` |
| `unlock_with_vault_password(self, vault_password: String)` (`:236`) | removed |
| `unlock_with_recovery_key(self, typed: String) -> Result<(), HostedError>` (`:251`) | unchanged |
| `change_vault_password(self, new_password: String)` (`:265`) | removed |
| `new_recovery_key(self) -> Result<String, HostedError>` (`:275`) | `new_recovery_key(self: Arc<Self>) -> Result<(), HostedError>` |
| — | `recovery_key_to_save(self: Arc<Self>) -> Result<Option<RecoveryKeyToSave>, HostedError>` |
| — | `confirm_recovery_key_saved(self: Arc<Self>, typed_group: String) -> Result<(), HostedError>` |
| — | `has_unsaved_recovery_key(self: Arc<Self>) -> Result<bool, HostedError>` |

All new async ones go through `off_caller` like their neighbours.

`sync/hosted/types.rs`: `SetupStep` (`:9-22`) gains `SaveRecoveryKey` and
`Unlock { has_recovery_key: bool }`; `From` (`:24-35`) maps them. Remove
`min_vault_password_length()` (`:41`) and its re-exports (`sync/mod.rs:18`, `lib.rs:49`). Add
`#[derive(uniffi::Record)] RecoveryKeyToSave { recovery_key: String, replaces_old: bool,
confirm_group: u32 }`. Kotlin's generated `toString` and Swift's `description` will print the key:
shells must not log this record.

`sync/hosted/errors.rs`: remove `VaultPasswordTooShort` (`:91`, mapped `:151-152`) and
`WrongVaultPassword` (`:94`, `:154`); add `RecoveryKeyConfirmMismatch`. Note the UniFFI error codes
shift (Android `futo_notes_ffi.kt:16979-16982` today); bindings are regenerated, nothing to hand-fix.

`sync/hosted/secrets.rs`: `VaultSecretStore` (foreign trait, `:29-47`) gains
`pending_recovery_key() -> Result<Option<String>, SecretStoreError>`,
`set_pending_recovery_key(pending: String) -> Result<(), SecretStoreError>`,
`delete_pending_recovery_key() -> Result<(), SecretStoreError>`; the adapter (`:56-152`) forwards
them. A foreign trait has no defaults, so iOS and Android stop compiling until they implement
these three — intended.

`sync/hosted/tests.rs`: delete `the_minimum_vault_password_length_comes_from_the_engine` (`:187`);
its test store (`:169` area) implements the three new methods.

### Tauri commands (`apps/tauri/src-tauri/src/sync/hosted_commands.rs`, registered in `application.rs:146-162`)

| Today | After |
|---|---|
| `e2ee_hosted_min_vault_password_length()` (`:255`) | removed |
| `e2ee_hosted_create_vault(state, vault_password: String) -> Result<String, _>` (`:263`) | `e2ee_hosted_create_vault(state) -> Result<(), HostedErrorOutput>` |
| `e2ee_hosted_unlock_with_vault_password(state, vault_password)` (`:275`) | removed |
| `e2ee_hosted_change_vault_password(state, new_password)` (`:308`) | removed |
| `e2ee_hosted_new_recovery_key(state) -> Result<String, _>` (`:323`) | `-> Result<(), HostedErrorOutput>` |
| — | `e2ee_hosted_recovery_key_to_save(state) -> Result<Option<RecoveryKeyToSaveOutput>, HostedErrorOutput>` |
| — | `e2ee_hosted_confirm_recovery_key_saved(state, typed_group: String) -> Result<(), HostedErrorOutput>` |
| — | `e2ee_hosted_has_unsaved_recovery_key(app, state, server_url: Option<String>) -> Result<bool, HostedErrorOutput>` (same `adopt_or_build` shape as `e2ee_hosted_has_saved_vault`, `:434-441`) |

`frontend_contract/hosted.rs:385-412` `SetupStepOutput` gains `SaveRecoveryKey` and
`Unlock { has_recovery_key: bool }` (camelCase `hasRecoveryKey`); add `RecoveryKeyToSaveOutput`
(`recoveryKey`, `replacesOld`, `confirmGroup`). `frontend_contract/hosted_error.rs`: remove
`VaultPasswordTooShort` (`:68`, `:121-123`) and `WrongVaultPassword` (`:72`, `:124`); add
`RecoveryKeyConfirmMismatch`. Regenerate `src/features/sync/syncContract.generated.ts`.
`password_store.rs` `KeyringVaultSecrets` (`:280-419`) implements the three pending-recovery-key
methods as one more keyring entry, named in that file's existing scheme.

### Puppet verbs (same names on all three platforms)

| Verb | After |
|---|---|
| `CreateVault {vaultPassword, repeat?}` | `CreateVault {}` — no arguments |
| `ChangeVaultPassword`, `CancelVaultPasswordChange`, `OpenVaultPasswordChange` | removed |
| `SelectUnlockMethod {method}` | `method ∈ {anotherDevice, recoveryKey}` |
| `UnlockVault {vaultPassword \| recoveryKey}` | `UnlockVault {recoveryKey}` only |
| `SetRecoveryKeySaved {saved}` | removed |
| `ContinueRecoveryKey` | moves from the key screen to the confirm screen; no precondition |
| new `ConfirmRecoveryKey {group}` | types the group and submits |
| new `BackToRecoveryKey` | confirm screen → key screen |
| `CopyRecoveryKey`, `SaveRecoveryKey {path}` (desktop), `ShareRecoveryKey` (mobile), `ReplaceRecoveryKey` | unchanged |

Desktop test hook `window.__testSync.connectHosted` (`src/features/sync/testHostedSync.ts:255`):
options become `{ serverUrl, regionId, door?: 'recoveryKey', recoveryKey?, stopAtStep? }`
(`vaultPassword` gone; `TestUnlockDoor = 'recoveryKey'`, `:68`). On `createVault` it calls
`createHostedVault()`, then on `saveRecoveryKey` reads `recoveryKeyToSave`, records
`progress.recoveryKey`, and confirms by typing `confirmGroup` of the key unless
`stopAtStep === 'saveRecoveryKey'`. The default door is `recoveryKey` (`:292`).

---

