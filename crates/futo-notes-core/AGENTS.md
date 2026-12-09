# AGENTS.md - FUTO Notes Core

Shared Rust crate imported across the workspace — by the Tauri app and, via the `futo-notes-ffi` UniFFI facade, the native iOS/Android shells. Contains portable, stateless capabilities used by the note store and sync orchestrator.

**Do not reimplement logic that exists here.** The desktop Tauri adapter imports functions directly from this crate. TypeScript reaches it through Tauri commands; the only permitted TS mirrors are the conformance-locked ones in `packages/editor` (root AGENTS.md §4, M6).

## Modules

- **`files/`**: Filename/title rules, path safety, timestamps, atomic writes, parked-backup recovery, and case/normalization-safe renames. `mod.rs` is the public facade; focused child modules own each capability.
- **`files/rename_journal/`**: the durable local rename journal's record and sync's view of it (bind, acknowledge, chains). `futo-notes-store` owns every write that moves a file; it lives here so sync can read it without depending on the store.
- **`hash.rs`**: SHA-256 content hashing for sync — `hash_sha256()` and `hash_sha256_bytes()`. Any hash change breaks sync protocol compatibility.
- **`merge.rs`**: compatibility facade for `futo-notes-merge`, the portable three-way source merge shared by sync, store and editor history adoption.
- **`e2ee/`**: AES-GCM, password keys (PBKDF2 and Argon2id), versioned note frames, vault-key wrapping under a recovery key (hosted) or a password (self-hosted), Crockford-base32 recovery keys, X25519 sealed boxes for QR pairing (keyed by the X25519 shared secret plus a code secret that travels only inside the QR code), and agent-pairing invites (`invite.rs`: link format, HKDF wrap key, AES-GCM with the token as associated data). `mod.rs` preserves the public crypto contract while child modules own the wire capabilities.
- **`crash_report_scrub/`**: the crash-report privacy rule — replaces vault paths, home, username, the note route and bare note names with placeholders. `mod.rs` owns the report fields, `scrubber.rs` the rules, `relative_path.rs` the placeholder shape, `text_matching.rs` separators and boundaries. Pure; `futo-notes-store` gathers its context.
- **`conflict_names.rs`**: Deterministic and dated conflict-copy filenames.
- **`image`**: re-export of `futo-notes-image` (image-extension classification, conformance-locked to the editor package).
- **`journal/`**: The instance journal — a local, size-capped JSONL event log of what a running app instance actually did. `mod.rs` owns the `Journal` handle and the envelope; child modules own the segment ring, the background writer thread, and the reader. It lives in the app data dir, never in a vault, and is never uploaded. This is the one place in the crate that owns a thread; keep it std-only (no tokio) so every shell can carry it.
- **`stderr_log.rs`**: `log_to_stderr!`, the only way shipped Rust in any crate prints a diagnostic. `println!`/`eprintln!` panic once the launching terminal is gone, which aborts the desktop release app; `[workspace.lints]` denies them outside tests and `just rust-lint` enforces it, for code compiled on the host target.

Durable vault/search/watcher state belongs to `futo-notes-store`. Connection, checkpoint, protocol, and live-task state belongs to `futo-notes-sync`; do not add those lifecycles here.

## Testing

Each module has inline `#[cfg(test)]` tests. Integration tests in `crates/futo-notes-core/tests/`. Run:

```bash
cargo test -p futo-notes-core
just test-rust-full
```

Core invariant properties run in ordinary `cargo test`. Do not park a production
defect behind `#[ignore]`; record a behavioral divergence in `docs/spec/` and keep
an executable regression at the narrowest public seam while fixing it. `#[ignore]`
is reserved for tests that genuinely require an external environment.

## Verification (Required)

| What changed | Run |
|---|---|
| File operations | `cargo test -p futo-notes-core` + `cargo test -p futo-notes-store` |
| E2EE, merge, or conflict behavior | `cargo test -p futo-notes-core -p futo-notes-merge` + `cargo test -p futo-notes-sync` + `just test-cross-platform` |
| Hash computation | `cargo test -p futo-notes-core` + `just test-cross-platform` — any hash change breaks sync protocol compatibility |
