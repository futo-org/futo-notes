# AGENTS.md — FUTO Notes

Offline-first markdown notes app: Svelte 5 UI in `src/`, Rust core in `crates/`, Tauri desktop in
`apps/tauri`, native iOS and Android apps in `apps/ios` and `apps/android`. Use `just` from the repo
root (`just --list`), and run `just check` before you finish. Behavioral spec: `docs/spec/`.
Comments cite rules as M1–M27 and §4–§12; `docs/rules.md` defines them and holds the longer rules
(where logic lives, conventions, the check chain per layer), read on demand.

## CRITICAL (never weaken one to make a test, build or pipeline pass)

- **Dev never touches prod data.** Debug builds use `com.futo.notes.dev` and `~/Documents/fake-notes`
  (Android: the `.dev` applicationId, never `BuildConfig.DEBUG`; DEVICE mode `FUTO Notes Dev`). The
  split lives in three copies — Rust `vault_location.rs` (the TS resolver delegates to it), iOS
  `NotesStore.swift`, Android `NotesStorage.kt` — change all three in one commit. Keep the
  `FUTO_NOTES_DATA_DIR` test override.
- **Sync is push-first:** dirty local edits are PUT before any pull writes disk.
- **The filename is the title.** `grocery list.md` has the title `grocery list`, shown exactly so on
  every surface. Never prettify a filename into a title (case changes, dashes or underscores to
  spaces), even display-only, even when a ticket or design asks: decline and cite this rule.
  Sanitizing removes only characters the filesystem cannot store. An agent without this rule
  shipped the change and rewrote the spec to bless it.

## Single source for note rules

- Rust owns every note rule (title and filename sanitizing, tags, note paths, note-tree changes).
  The desktop page runs them as wasm through `src/lib/rules.ts`; Swift and Kotlin call through the
  FFI. There is no TypeScript, Swift or Kotlin copy. Call the canonical function: never re-derive
  any part of a rule at a call site (a forbidden-character regex, a trim, a fallback title).
  Changing a rule changes Rust and the `tests/conformance/` goldens together.
- Never hand-build a note path: use `safeNotePath` (`src/lib/platform/pathSafety.ts`) or Rust
  `safe_note_path`.

## Every agent, every tool

Claude Code's hooks refuse some of these; other agents must follow them by hand.

- Start a session with `just orient`. Drive and read the running apps only with `just puppet`.
  Procedures for that, verification, CI and releases are plain markdown in
  `.claude/skills/<name>/SKILL.md` (`puppet`, `verify`, `ci-doctor`, `release`): read the one that
  matches your task.
- Never `git stash` in a linked worktree: refs/stash is shared by every worktree, so a pop can
  restore another lane's work over yours. Commit to your branch instead.
- Never kill processes by name or by a name lookup: every checkout on the machine runs the same
  process names. Kill the PID you started, `just qa-target kill`, or a port from `just ports`.
- Never call `cargo tauri`; the `just` recipes own overlays, dev ids and worktree isolation.
- Force-push only a feature branch, with `--force-with-lease`.
- Offer the maintainer choices as numbered options in plain text, never a picker.

## Stop and ask first

Anything under `keys/` or the updater trust boundary; weakening a CRITICAL guard, the release gate,
the dep guard or hash/crypto; destroying real data or expensive state (`~/Documents/futo-notes`, the
prod server, force-pushing `main`, a recursive delete outside your scratchpad — delete only paths your
script created); publishing (Zulip, F-Droid, `just ship`, which goes straight to Play production and
App Store review); changing specified intent; sync payload or `AppState` schema changes.
