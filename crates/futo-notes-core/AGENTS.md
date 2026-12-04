# AGENTS.md - FUTO Notes Core

Stateless capabilities shared by the store, sync, Tauri and FFI. Durable vault/search/watcher state belongs to `futo-notes-store`; connection, checkpoint and live-task state to `futo-notes-sync`.

- `files/rename_journal/` lives here so sync can read it without depending on the store; the store owns every write that moves a file.
- `journal/` (instance journal) lives in the app data dir, never in a vault, and is never uploaded. It is the crate's only thread owner: keep it std-only (no tokio) so every shell can carry it.
- Shipped Rust prints diagnostics only through `log_to_stderr!` (`stderr_log.rs`): `println!`/`eprintln!` panic once the launching terminal is gone, aborting the desktop release app.
- Never park a production defect behind `#[ignore]`; record the divergence in `docs/spec/` and keep a regression at the narrowest public seam. `#[ignore]` is only for tests needing an external environment.

## Verification

Beyond `just check`: E2EE, merge, conflict-name or hash changes also run `cargo test -p futo-notes-sync` and `just test-cross-platform` (any hash change breaks sync protocol compatibility). File-operation changes also run `cargo test -p futo-notes-store`.
