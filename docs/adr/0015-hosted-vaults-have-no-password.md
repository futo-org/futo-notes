# Hosted vaults have no password

> **Status: Proposed.** It changes the hosted key material and crypto (root `AGENTS.md`, "Stop and ask first"). The
> product owner signed off on exactly this change on 2026-12-07: drop the hosted vault password,
> store the recovery-key wrapping in the primary key-material fields, and make new recovery keys
> 256 bits. Nothing else about crypto or payloads is signed off. It amends decisions 4, 5, 6, 7
> and 10 of [ADR 0003](0003-hosted-sync-client-flow.md) and decisions 5, 7 and 11 of
> [ADR 0014](0014-hosted-sync-on-the-regional-service.md). Self-hosted sync is not touched.

## Context

Until now a hosted vault was locked by a vault password: a second password, separate from the FUTO
login, that wrapped the vault key with Argon2id (ADR 0003 decision 7). The recovery key was a second
wrapping of the same vault key, on the server beside the first.

That password was the weakest link. The server holds the wrapped key, so anyone who got a copy of
it could guess passwords offline, and a person's own password is far weaker than a random key. It
also made people type and remember a second secret, and every device that joined by QR code never
needed it.

## Decision

1. **A hosted vault has no password.** The app makes the 32-byte vault key on the device, and the
   device keeps it in the OS secret store (Keychain, Keystore or the desktop keyring).
2. **The only fallback is a recovery key.** It is 32 random bytes from the OS random generator,
   written as 56 Crockford base32 symbols in 14 groups of 4: 52 symbols of key and 4 check symbols.
   The check catches every single wrong symbol and every swap of two neighbours, on the device,
   before anything is sent. The wrap key is HKDF-SHA256 of the key bytes with a random 16-byte
   salt. The old 128-bit keys (7 groups) still parse and still open vaults wrapped under them.
   Only 256-bit keys are made.
3. **The server stores one wrapping**: the vault key under the recovery key, in the existing primary
   key-material fields, marked `key_kdf: {"kdf":"hkdf-sha256"}`. The `recovery_*` fields are not
   used. The server code does not change.
4. **The recovery key is shown once, and the screen cannot be skipped.** "Save your recovery key"
   has Copy, Save file or Share, and a checkbox that enables Continue. It has no close, no Done and
   no way to the account card. The key is written to the secret store before the server is asked to
   store the wrapping, and deleted when the person confirms. If the app is killed first, the key is
   still there and the screen returns at the next launch. There is no type-back (ADR 0003
   decision 6 stands).
5. **A new device gets in by QR code or by recovery key.** Scanning from an unlocked device is the
   default door, and typing the recovery key is the other. Nothing else opens a vault.
6. **"New recovery key"** replaces the old key on any unlocked device, after a question, and goes
   through the same save screen. The old key stops working at once. Showing the current key again
   is not offered.
7. **Vaults made by older builds** are never asked for a password. They unlock by QR code or by
   their old recovery key. The first device on a new build that holds the vault key rewrites the
   stored material: an old recovery envelope is moved into the primary fields byte for byte, and a
   vault with no recovery envelope is given a new recovery key, shown on the save screen. A vault
   with no recovery key can be opened only by QR code until then. If the rewrite fails, the device
   carries on and the vault stays readable.
8. **Self-hosted sync is unchanged.** One password still logs in and unlocks, and its bytes on the
   wire do not change.

## Consequences

- **If a person loses every device and the recovery key, the notes cannot be recovered by anyone.**
  The screen says so, as before.
- **The server never holds anything that can decrypt a vault.** It has the vault key wrapped under a
  256-bit random key, and no password to guess. FUTO cannot hand over readable notes even under
  legal pressure.
- A 128-bit key would have been the weakest link and the thing a recorder keeps for later
  decryption, so new keys are 256 bits.
- The recovery key is longer to type (56 symbols). The default is QR pairing, and the check symbols
  catch typos on the device.
- Builds from before this change cannot open new vaults: they cannot read `{"kdf":"hkdf-sha256"}`
  (it has no `iterations`) and show an error. The alpha testers are told.
- A vault password no longer needs a minimum length, a strength meter or a change screen. Their
  code, catalog strings and errors are removed.
- Every shell now holds one more secret, an unconfirmed recovery key, with the same protection as
  the vault key.
