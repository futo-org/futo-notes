# Drop the vault passphrase from hosted sync: implementation design

Status: design for implementation. Nothing here changes self-hosted sync.

Client paths are relative to `/home/justin/Developer/futo-notes-agent-pairing` (branch
`agent-pairing`). Server paths are relative to `/home/justin/Developer/futo-notes-server`
(`main`). Line numbers are from those checkouts on 2026-12-07.

## What changes, in one paragraph

A hosted vault is created with no password. The app generates the 32-byte vault key and a
recovery key, wraps the vault key under the recovery key, and stores that one wrapping on the
server in the existing primary key-material fields, marked by `key_kdf: {"kdf": "hkdf-sha256"}`.
The device keeps the vault key in its OS secret store. A new device gets the key only by QR
pairing or by typing the recovery key. The recovery key is shown right after creation and the
person must type one group of it back before the wizard finishes; until then the key is kept in
the secret store and comes back on every launch. Any unlocked device can issue a new recovery key,
which replaces the old one and goes through the same save-and-confirm screens. Vaults created by
older builds (Argon2id password envelope) are never asked for a password: they unlock by QR or by
their recovery key, and the first unlocked new-build device rewrites them to the new shape. The
server code does not change.

## Parts

Section numbers are kept, so "section 4" means the same thing in every part.

- [Sections 1 to 3: server contract, legacy vaults, recovery key](drop-vault-passphrase/server-and-recovery-key.md)
- [Section 4: Rust engine API after the change](drop-vault-passphrase/engine-api.md)
- [Sections 5, 6 and 8: save screen, unlock screen, the start-after-unlock gap](drop-vault-passphrase/screens.md)
- [Section 7: what gets deleted](drop-vault-passphrase/deletions.md)
- [Sections 9 and 10: test plan and work split](drop-vault-passphrase/tests-and-work-split.md)

---

## Open points

1. **Confirm mechanism is my call.** Type-back of one random group reverses ADR 0003 decision 6
   ("No type-back"). If the product owner prefers a lighter step, the engine API stays the same with
   `confirm_group` ignored and `confirm_recovery_key_saved` taking no argument — but a checkbox is
   what the brief calls clicking through blindly.
2. **Upgrading legacy-without-envelope vaults issues a recovery key unprompted.** The person
   unlocked by pairing, opens the app, and is shown a new key to save. I chose it because that vault
   otherwise keeps a password-only wrapping on the server forever. Alternative: leave such vaults
   alone (staging can be wiped anyway).
3. **Cold-start navigation hooks are named, not verified.** I pointed at
   `navigation.isPresenting(.sync)` (iOS) and `Screen.Sync` (Android) and at
   `resumeHostedSessionOnBoot` (desktop) but did not check how each shell opens Settings → Sync
   programmatically at launch, nor whether iOS's landing logic (`AppSheets.swift`) would fight a
   presentation at that moment.
4. **Default unlock door.** I chose Scan as the default selection. If a shell's scan door mints a
   relay code on selection rather than on a button press, change the default to Recovery key in that
   shell instead of adding an auto-mint.
5. **Older builds against new vaults.** An alpha build from before this change will fail to parse
   `{"kdf":"hkdf-sha256"}` (missing `iterations`) and show an error. Not designed around: staging may
   be wiped and alpha builds are replaced. Say so in the release note to testers.
6. **Drift registry and localization audit behavior** when mirrors or keys disappear one platform at
   a time: I did not run either check, so the sequencing advice in section 10 is a guess at what they
   enforce.
7. **ADR number.** 0015 is the next free number on `agent-pairing`; another branch may have taken it
   by merge time.
8. **`docs/qa/` files** hold past run results; I gave them to I and A to rewrite the steps. If those
   documents should only be changed by an actual QA run, move them to S as "steps only, results
   pending".

---

## Amendments from the product owner (2026-12-07). These OVERRIDE anything above that disagrees.

### A1. New recovery keys carry 256 bits, not 128

Reason: with no passphrase, the recovery-key wrapping is the only copy of the vault key the server
holds, and the vault key is 256 bits. A 128-bit recovery key would be the weakest link, and it is
exactly what a record-now-decrypt-later collector keeps. Signal's backup recovery key is 64
characters. Section 3's "Keep the format unchanged" is overridden.

- New keys: 32 random bytes from the OS RNG.
- Encoding: stay with Crockford base32 and the same normalization on input (case-insensitive,
  dashes and whitespace ignored, `O→0`, `I/L→1`). Displayed in whole groups of 4, every group the
  same size, no short last group. Include check symbols that catch every single-character
  substitution and every adjacent transposition, as the v1 check does. R chooses the exact layout
  (for example 52 data symbols + 4 check symbols = 14 groups) and documents it in
  `recovery_key.rs`; the v1 mod-37 arithmetic used a `u128` and must not be reused unchanged.
- Wrap key for a 32-byte key: HKDF-SHA256(ikm = the 32 key bytes, salt = 16 random bytes,
  info = `"futo-notes recovery envelope v2"`). v1 (16-byte) keys keep the v1 info label.
- The stored discriminator stays `key_kdf: {"kdf":"hkdf-sha256"}`. Which label applies is decided
  by the length of the key the person typed: a v1 key derives with the v1 label, a v2 key with the
  v2 label. Do not add fields to `key_kdf`.
- Parsing accepts BOTH formats, told apart by symbol count, each with its own check. A mistyped key
  of either length is reported as a typo on the device with nothing sent, as today.
- Only v2 keys are ever generated. Vaults whose stored wrapping is under a v1 key (moved legacy
  envelopes) keep working with that v1 key; they are NOT silently re-keyed. "New recovery key"
  issues a v2 key.
- Tests: known-answer vectors for the v2 derivation and wrapping computed with an independent
  implementation (the repo already does this with OpenSSL / Python `cryptography` for AES-GCM,
  Argon2id and pairing); round-trip, every-single-substitution and every-adjacent-transposition
  tests for the v2 check; v1 keys still parse and still open v1 envelopes.
- Everything in sections 4 to 6 that says "7 groups" or "group {group} of 7" follows the new layout.

### A2. Confirming the save is a checkbox, not type-back

Section 5's confirm screen is overridden. ADR 0003 decision 6 ("No type-back") stands.

- One screen for `SetupStep::SaveRecoveryKey`: the key, Copy, Save file (desktop) / Share (iOS,
  Android), the warning, the "replaced" line when `replaces_old`, a checkbox "I saved my recovery
  key", and Continue, which is enabled only while the checkbox is ticked. No skip, no close, no
  route to the account card.
- Engine: `confirm_recovery_key_saved()` takes no argument and cannot fail on a mismatch. Drop
  `confirm_group`, `RecoveryKey::group` / `group_matches`, the `group` field of the pending record
  and `HostedError::RecoveryKeyConfirmMismatch`, and the `recoveryKey.confirm.*` and
  `errors.recoveryKeyConfirmMismatch` catalog keys.
- Everything else in section 5 stays: the pending record in the OS secret store is the "not yet
  confirmed" state, it is written before the server PUT, it survives a restart, each shell checks
  `has_unsaved_recovery_key()` at launch and brings the screen back, and the key is not kept after
  confirmation ("New recovery key" on the account card, never "Show recovery key"). This is what
  makes it hard to skip: the screen cannot be left, and it returns on every launch until confirmed.

### A3. Open points, decided

- Open point 2: accepted as designed (a legacy vault with no recovery envelope is given a v2
  recovery key by the first unlocked new-build device and shows the save screen).
- Open point 4: Scan is the default door; a shell whose scan door would mint a code on selection
  makes Recovery key the default instead.
- Open point 5: accepted; the tester note will say older alpha builds cannot open new vaults.
- Open point 8: `docs/qa/*` step text is updated by I and A; results sections are left for a real run.

### A4. Sign-off

The repo's AGENTS.md asks for explicit sign-off before crypto or sync-payload changes. The product
owner gave it for exactly this change on 2026-12-07: drop the hosted vault passphrase, store the
recovery-key wrapping in the primary key-material fields, and move new recovery keys to 256 bits.
Nothing else about crypto or payloads is signed off. Self-hosted bytes on the wire must not change.
