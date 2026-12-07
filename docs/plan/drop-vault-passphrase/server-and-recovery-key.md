# Drop the vault passphrase: server contract, legacy vaults, recovery key

Part of the design in [`../drop-vault-passphrase.md`](../drop-vault-passphrase.md). The
product-owner amendments there override this part where they disagree.

## 1. Server contract

### What the hosted server requires and validates today

The hosted `PUT /api/collections/{id}/key` handler is the shared one, wrapped in a strict-field
filter:

- `internal/hosted/api/keys.go:16-17` — the only accepted fields are `key_salt`, `key_kdf`,
  `encrypted_vault_key`, `previous_key_updated_at`, `recovery_key_salt`, `recovery_key_kdf`,
  `recovery_encrypted_vault_key`. Any other field is `400 invalid_request`
  (`keys.go:36-47`). Body cap 64 KiB (`keys.go:20`, `:29`). **Note: `key_updated_at` is not
  accepted in a PUT body**; the client already nulls it before a rotation
  (`crates/futo-notes-sync/src/hosted/vault/rewrap.rs:95`) and a fresh claim never has it.
- `internal/syncapi/collections.go:179-190` — **the primary envelope is mandatory**:
  `key_salt` non-empty (`:179`), `encrypted_vault_key` non-empty (`:183`), `key_kdf` present and
  a JSON object (`:187`). Nothing inside `key_kdf` is inspected (`isJSONObject`, `:119-122`).
- `collections.go:191` — `previous_key_updated_at`, when present, must be non-empty.
- `collections.go:143-158` — the recovery fields are all three or none (`null` counts as
  absent); when present, salt and ciphertext non-empty and `recovery_key_kdf` an object.
- `internal/collections/key.go:184-229` — a PUT replaces both envelopes; with no recovery fields
  the stored recovery envelope is **deleted** (`key.go:226-227` →
  `internal/hosted/api/recovery.go:86-88`, `DELETE FROM collection_recovery_envelopes`).
- A claim (no `previous_key_updated_at`) never overwrites; it returns the authoritative material.
  A rotation with a stale token is `409 {"error":"key conflict","currentKey":{...}}`
  (`collections.go:209-211`).
- GET returns the recovery fields only when a recovery envelope is stored
  (`key.go:139-150`, `recovery.go:70-81`).

So the server requires the primary triple and treats every byte of it as opaque.

### Decision: option (a), the recovery-key wrapping lives in the primary slot

The single wrapping goes in `key_salt` / `key_kdf` / `encrypted_vault_key` with
`key_kdf = {"kdf": "hkdf-sha256"}` as the discriminator. No `recovery_*` fields are ever sent by
a new client. Zero server code change: the server already requires exactly these three fields and
ignores their meaning.

Why not (b), keeping the wrapping in `recovery_*` and putting something in the primary slot: the
primary slot is mandatory (`collections.go:179-190`), so (b) would need a placeholder primary
envelope (a fake salt and ciphertext) that every client has to know to ignore. That is a lie in
the data. Option (a) also gives the legacy upgrade (section 2) for free: an old vault's recovery
envelope moves into the primary slot byte for byte.

The wrapping is exactly today's recovery envelope crypto, unchanged, so a recovery key that opened
an old vault's `recovery_*` envelope opens the same bytes once moved to the primary slot:

- salt: 16 random bytes, hex (32 chars);
- wrap key: HKDF-SHA256(ikm = the 16 recovery-key bytes, salt, info =
  `"futo-notes recovery envelope v1"`) → 32 bytes
  (`crates/futo-notes-core/src/e2ee/recovery_key.rs:104-110`);
- ciphertext: AES-256-GCM, hex of `IV(12) ‖ ciphertext(32) ‖ tag(16)` = 120 hex chars
  (`crates/futo-notes-core/src/e2ee/cipher.rs:26-41`).

### Exact JSON

Creating a vault (a claim; `PUT /api/collections/{id}/key`):

```json
{
  "key_salt": "<32 hex chars>",
  "key_kdf": { "kdf": "hkdf-sha256" },
  "encrypted_vault_key": "<120 hex chars>"
}
```

Issuing a new recovery key (a rotation):

```json
{
  "key_salt": "<32 hex chars, fresh>",
  "key_kdf": { "kdf": "hkdf-sha256" },
  "encrypted_vault_key": "<120 hex chars, the same vault key under the new recovery key>",
  "previous_key_updated_at": "<key_updated_at exactly as last read>"
}
```

Upgrading a legacy vault that has a recovery envelope (a rotation; see section 2):

```json
{
  "key_salt": "<the stored recovery_key_salt>",
  "key_kdf": <the stored recovery_key_kdf, i.e. {"kdf":"hkdf-sha256"}>,
  "encrypted_vault_key": "<the stored recovery_encrypted_vault_key>",
  "previous_key_updated_at": "<key_updated_at exactly as last read>"
}
```

What a new client expects on GET (`GET /api/collections/{id}/key`):

```json
{ "key": { "key_salt": "…", "key_kdf": { "kdf": "hkdf-sha256" },
           "encrypted_vault_key": "…", "key_updated_at": "2026-12-07T10:00:00.123456789Z" } }
```

or `{"key": null}` for no vault. Anything else is a legacy vault (section 2). A new client must
still parse `recovery_*` fields when present.

### Client parsing change this forces

`KeyKdf.iterations` is a required `u32` today (`crates/futo-notes-core/src/e2ee/vault_key.rs:34-45`),
so `{"kdf":"hkdf-sha256"}` would fail to deserialize. Change it to
`#[serde(default, skip_serializing_if = "is_zero")] pub iterations: u32`. PBKDF2 and Argon2id
material always has non-zero iterations, so self-hosted bytes on the wire are unchanged. Do not
make it `Option<u32>`: that churns every self-hosted reader of `kdf.iterations` for no gain.

### Server docs (OpenAPI descriptions only; no code)

In `docs/openapi-hosted.yaml`:

- Overview bullet "Recovery envelope" (`:36-39`) and `putCollectionKey` description
  (`:1512-1527`): add that current clients store the recovery-key wrapping in the primary fields
  (`key_kdf` `{"kdf":"hkdf-sha256"}`) and send no recovery fields, and that the recovery fields
  remain for vaults written by older clients; a rotation without them deletes a stored envelope.
  Replace "Changing the vault password re-wraps the same vault key, so a client doing it must send
  the recovery envelope again…" with neutral wording ("a client that wants to keep a stored
  recovery envelope must send it again in the same request").
- `HostedKeyMaterial` description (`:2457-2472`): no change needed.

`docs/openapi.yaml` `KeyMaterial` (`:1429-1449`) says "never sees the vault password, the
password-derived key, or the vault key". Leave it; it is the self-hosted contract and still true.
The `/dev` page (`internal/hosted/api/devui.html:425-427`) PUTs opaque test strings and needs no
change. Optional, not required: the code comment `internal/collections/key.go:28-30` ("under a
recovery key instead of the vault password").

---

## 2. Legacy vaults

A legacy vault is any GET whose primary `key_kdf.kdf` is not `"hkdf-sha256"` (in practice
`argon2id`; `pbkdf2-sha256` from v1 hosted clients is treated the same). It may or may not carry a
recovery envelope.

**Behavior on a device that does not hold the key** (`current_step` → `Unlock`):

- `SetupStep::Unlock { has_recovery_key }` where `has_recovery_key` is true when the primary is
  `hkdf-sha256` or a complete recovery envelope is present.
- With a recovery envelope: two doors, Scan and Recovery key. `unlock_with_recovery_key` reads the
  primary slot when it is `hkdf-sha256`, otherwise the recovery envelope. Never a password field.
- Without one: only the Scan door, plus the plain line `sync.hosted.unlock.noRecoveryKey`
  (wording in section 6). `unlock_with_recovery_key` still answers `HostedError::NoRecoveryKey`
  if a shell calls it anyway. Nothing crashes; sign-out stays reachable.

**Rewrite on an unlocked new-build device: yes, at the first `current_step` that finds this device
holding the key.** Reason: the whole point of the decision is that the server stops holding a
human-chosen-password wrapping, which is open to unlimited offline guessing. Leaving the Argon2id
envelope until some unrelated write would keep it there indefinitely, because nothing else in the
new client writes key material. The rewrite costs the person nothing when a recovery envelope
exists (their recovery key keeps working):

- **Legacy with recovery envelope:** one rotation PUT moving the three `recovery_*` values into the
  primary slot, no recovery fields (JSON in section 1). The server drops the Argon2id envelope and
  deletes the recovery row. No new recovery key; the old one still opens the moved bytes.
- **Legacy without recovery envelope:** the vault has no server-side door except the password.
  Issue a new recovery key exactly as "New recovery key" does (rotation PUT of a fresh
  `hkdf-sha256` primary) and return `SetupStep::SaveRecoveryKey`, so the person saves and confirms
  it. `replaces_old` is false (there was no old recovery key).
- **Best effort:** any failure (`402` on a lapsed account, `409` because another device rotated,
  network) is swallowed, logged at debug, and `current_step` answers `Ready`. A 409 adopts the
  server's `currentKey` as `rewrap` already does. The next `current_step` tries again. A rewrite
  never blocks a device that can already sync.

This is the only place `current_step` writes key material.

---

## 3. Recovery key

Current format (`crates/futo-notes-core/src/e2ee/recovery_key.rs`):

- 16 random bytes from the OS RNG: **128 bits of entropy** (`:11`, `:35-37`).
- Crockford base32 (`0-9A-Z` minus `I L O U`, `:14`), 27 data symbols carrying 135 bits with 7 zero
  padding bits (`:21-26`), plus **one check character** = the key as a big-endian u128 mod 37
  over Crockford's 37-symbol check alphabet (`:15-19`, `:112-114`). Catches every single-character
  substitution and every adjacent transposition.
- Displayed as 7 groups of 4 joined by dashes, 34 characters (`:143-149`). Parsing is
  case-insensitive, ignores dashes and whitespace, maps `O→0`, `I/L→1` (`:51-60`).
- KDF: HKDF-SHA256, 16-byte random salt, info `"futo-notes recovery envelope v1"` (`:104-110`).
  No slow KDF is needed at 128 bits.

128 bits is the bar; it is met. **Keep the format unchanged.** Unchanged format also keeps every
recovery key already handed out to alpha testers working after the legacy move.

Add one helper to `RecoveryKey` for the type-back confirm (section 5):

```rust
/// The four characters of group `index` (1..=7), as displayed.
pub fn group(&self, index: u32) -> String;
/// Whether `typed` is group `index`, after the same normalization `parse` applies
/// (case, dashes, whitespace, O→0, I/L→1).
pub fn group_matches(&self, index: u32, typed: &str) -> bool;
```

---

