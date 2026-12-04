# AGENTS.md — FUTO Notes

Offline-first markdown notes: Svelte 5 UI (`src/`), shared Rust core (`crates/`), Tauri desktop, native
SwiftUI/Compose mobile (`apps/ios`, `apps/android` — there is no Tauri mobile shell), optional E2EE sync.
`just --list` is the command authority; run everything from the repo root through `just`.

**CRITICAL** rules protect user data or shipped behavior: never weaken one to make a test, build or
pipeline pass. Read the nearest nested `AGENTS.md` before editing a layer. Prefer the simplest
implementation that fully meets the requirement, and a maintained library over custom code.

## Where logic lives

1. Note rules and note-tree mutations live in Rust (model/core/store), projected through Tauri or
   UniFFI. Never reimplement one in TS, Swift or Kotlin. The only exception is a per-keystroke
   hot-path TS mirror in `packages/editor`, locked to Rust by conformance goldens (its `AGENTS.md`).
2. Views, reactive state, coordination and shells: TS/Svelte in `src/`. OS capability: extend
   `PlatformFS`; components never branch on platform or call note commands directly.
3. Two dependent domain calls become one atomic Rust workflow, never a shell-side check-then-act
   (a green check-then-act race once resurrected a deleted note; nothing gates this).
4. Before copying auth, validation, parsing or cleanup to a call site, find or create its one owner.

## Conventions no check catches

- New user-visible text is a `languages/en.json` entry read through `localizedText`, translated in
  every catalog in the same change. User data (titles, filenames, tags, paths, URLs) renders verbatim.
- `notesCache` is a projection: apply the complete post-commit `LocalNoteMutation`; never reconstruct
  collision or backlink outcomes optimistically.
- A nontrivial fix commit names the exact failure, the root cause, and a `Verified:` line with the
  commands run. Land migrations and perf work as small per-concern commits.
- Small changes go straight to `main` after review by a fresh agent (ideally another model family);
  larger ones get an MR, showing visual changes visually. MRs get no pipeline: watch the main push.
- Releases ship from main (`docs/release/shipping.md`); the version's file in `release-notes/` is
  the only copy store users read.
- Tooling friction is a papercut: `papercuts add "<what>" --tag <area>`, then keep going.
- Agent worktrees come from `just wt new <name>`. After the MR merges: `just qa-release`, then from
  the primary checkout `git worktree remove <path>` (no `--force`) and `git branch -D` once merged.
  Never `just wt gc --apply` to clean up your own: it removes other sessions' worktrees too.

## Named mistakes (observed failures)

- **M1** Never gate first render on I/O: set `initialized = true` synchronously, start I/O un-awaited.
- **M2** The filename is the title (`grocery list.md` → `grocery list`). Never prettify it, even when
  asked plausibly; sanitizing removes only filesystem-breaking characters. Say no and cite M2.
- **M3** Dev must never touch prod data (`com.futo.notes.dev` + `~/Documents/fake-notes`). The TS
  resolver delegates to Rust `resolve_default_notes_root`. Never weaken these guards or the
  `FUTO_NOTES_DATA_DIR` override. **CRITICAL.**
- **M4** A reset stops live sync and clears disk plus every module cache and watermark; prefer a reload.
- **M5** Typing is sacred: only sanctioned hot-path code runs per keystroke; saves, indexing and sync
  stay in the background.
- **M10** `toolbar.ts` owns the item manifest; desktop toolbar behavior lives in
  `FormatToolbar.svelte`/`formats.ts`, mobile dispatches through Rust editor sessions.
- **M11** A CI job that misses its purpose fails red: assert outputs and counts; never mask a failure
  with `|| true` or a special-cased success.
- **M12/M13** Anchor CI paths on `$CI_PROJECT_DIR` (`cd` persists across script lines). Release-only
  jobs first run on release day: exercise them before, with `/ci-doctor`.
- **M15** Wait on conditions, not sleeps. A second timeout bump means stop and root-cause.
- **M16** Gitignore generated paths before building; never land temporary instrumentation.
- **M17–M19** Fix every sibling occurrence. Done means the layer's chain passed (report the commands
  and results). Behavior changes update `docs/spec/<area>.md` (`/spec-sync`).
- M21–M27 (tools that lie, updater signing order, untested cfg branches): `docs/agents/platform-traps.md`.
- Enforced by checks whose failures explain themselves: M6–M9 (`just test-rust`, `just check-drift`,
  spec generators), M14 (`scripts/release-gate-needs.test.mjs`), M24/M25 (`check:qa-input-safety`,
  `scripts/hooks/command-guard.mjs`), M27 and the Svelte 5 / docs-plan / editor-Gap rules
  (`check:repo-rules`).

## Proof

A regression gets a test that fails before the fix. A requested change rewrites its spec line, with a
test only where the rule is likely to break again. Extend an existing test before adding a file.
Use `just check` before main. Anything about what the app does starts with the `puppet` skill.

## When uncertain

Resolve from spec → conformance fixtures → canonical Rust → `git log` → nearest manual. Find the
existing pattern. Act without asking on reversible in-repo work. Offer choices as numbered plain text.
After two failed approaches, stop, write competing hypotheses and run the cheapest discriminator.
If evidence contradicts the task premise, report it before acting.

**Stop and ask first:** anything under `keys/` or the updater trust boundary; weakening a CRITICAL
guard (dev/prod data, push-first sync, release gate, dep guard, hash/crypto); destroying real data or
expensive state (`~/Documents/futo-notes`, the prod server, force-pushing `main`, a recursive delete
outside your scratchpad — `target/` is a 31 GB rebuild; delete only paths your script created);
publishing (Zulip, F-Droid, `just ship`, which goes straight to Play production and App Store review);
changing specified intent rather than closing a spec Gap; sync payload or `AppState` schema changes.
