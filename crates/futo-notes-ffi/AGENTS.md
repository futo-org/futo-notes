# AGENTS.md — futo-notes-ffi

UniFFI projection for the native shells; its public surface is the mobile API contract. A decision written here belongs in model/store/sync instead.

- Shell call sites are only a lower bound: never remove an exported function, record, error or callback because no shell calls it, without spec authorization.
- A new capability needs both shells; exporting what only Swift or only Kotlin calls leaves the other platform silently behind.
- A title with problems is an answer, not a failure: non-fatal validation returns a `uniffi::Record` (`Vec<TitleIssue>`), not an error.
- On macOS an APFS-cloned `target/` can hand cargo pre-branch artifacts: zero "Compiling" lines on a branch that touched a crate is the tell.
- Anything touching the open-or-flush path gets its test in `tests/open_note_flush.rs` (issue #89 lived between `classify_open_note` and `flush_draft`).

## Verification

`cargo test -p futo-notes-ffi` (not in `just check`), then `just build-rust-ios` / `just build-rust-android` and the owning shell's chain (`apps/ios/AGENTS.md`, `apps/android/AGENTS.md`).
