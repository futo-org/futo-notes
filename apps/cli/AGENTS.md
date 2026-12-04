# AGENTS.md — `futo-notes` CLI

Root `AGENTS.md` and `docs/spec/cli.md` apply; the spec is the contract. This crate is a **shell**
for headless Linux: note rules live in `futo-notes-store`, sync in `futo-notes-sync`, paths and
crypto in `futo-notes-core`. Nothing here decides a note or sync rule.

## Rules that are easy to break here

- **Every human string is a catalog entry** (`cli.*` in `languages/en.json`);
  `i18n::tests::every_literal_catalog_path_exists` fails on a missing path.
- **Never bootstrap.** `LocalNoteStore::new` and the workflows only.
- **Never read-then-write.** A two-step note change belongs in the store as one workflow (why
  `LocalNoteStore::append` exists).
- **The lock is CLI-only.** The engine's write locks are per-process, so the CLI must not share a
  vault with a running app; a documented limit, not something to paper over here.
- **No `println!`/`eprintln!`** (workspace lint): write through `output.rs`, which ignores a closed
  stream instead of panicking.
- **Debug builds use `futo-notes-cli-dev`** for config, cache and lock directories. Never weaken
  that split.

## Testing

`just test-cli` for anything here (plus the owning crate's chain when a workflow it calls changed).
Release: `just build-cli` or `just build-cli-static`; rehearse the `build:cli:linux` script in its
pinned image before pushing. Tests isolate `HOME`, `XDG_*` and `TMPDIR`, run with no controlling
terminal and clear `VISUAL`/`EDITOR`. `tests/server.rs` is `#[ignore]`d in plain `cargo test`; CI
runs it in `test:rust:workspace`.
