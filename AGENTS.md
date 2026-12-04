# AGENTS.md — FUTO Notes

Offline-first markdown notes app: Svelte 5 UI in `src/`, Rust core in `crates/`, Tauri desktop in
`apps/tauri`, native iOS and Android apps in `apps/ios` and `apps/android`. Use `just` from the repo
root (`just --list`), and run `just check` before you finish. Behavioral spec: `docs/spec/`.

## CRITICAL (never weaken one to make a test, build or pipeline pass)

- **Dev never touches prod data.** Debug builds use `com.futo.notes.dev` and `~/Documents/fake-notes`
  (Android: the `.dev` applicationId, never `BuildConfig.DEBUG`; DEVICE mode `FUTO Notes Dev`). The
  split lives in three copies — Rust `vault_location.rs` (the TS resolver delegates to it), iOS
  `NotesStore.swift`, Android `NotesStorage.kt` — change all three in one commit. Keep the
  `FUTO_NOTES_DATA_DIR` test override.
- **Sync is push-first:** dirty local edits are PUT before any pull writes disk.

## Stop and ask first

Anything under `keys/` or the updater trust boundary; weakening a CRITICAL guard, the release gate,
the dep guard or hash/crypto; destroying real data or expensive state (`~/Documents/futo-notes`, the
prod server, force-pushing `main`, a recursive delete outside your scratchpad — delete only paths your
script created); publishing (Zulip, F-Droid, `just ship`, which goes straight to Play production and
App Store review); changing specified intent; sync payload or `AppState` schema changes.
