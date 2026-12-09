# AGENTS.md — FUTO Notes Operating Manual

@README.md for project overview. `just --list` shows every command with its doc line; the
justfile is the command authority (longer rationale: `docs/agents/justfile-notes.md`).

FUTO Notes is an offline-first markdown app with a Svelte 5 editor, shared Rust core, Tauri
desktop, native SwiftUI/Compose mobile shells, and optional E2EE sync.

This root file contains only cross-layer decisions and recurring traps. **CRITICAL** rules protect
user data or shipped behavior; never weaken one to make a test, build, or pipeline pass.
Engineering defaults: the simplest implementation that fully meets the current requirement, and an
established, well-maintained library over a custom one.

**Read the nearest nested `AGENTS.md` before editing a layer.** Every crate in `crates/` has
one, as does `src/`, `packages/editor/`,
each app in `apps/`, `scripts/`, `tests/`, and `docs/spec/`.

For structural work, read `docs/architecture/codebase-organization.md`: use the narrowest real
owner, make shared code earn its scope, keep entry points as orchestration, co-locate tests, and
complete moves across code, tests, config, and docs. Its `spec/` means this repo's `docs/spec/`.
CRITICAL rules and behavioral specs take priority; report any conflict.

## 1. Quick start

Use `just` from the repo root (`just install`, `just tauri-dev`, `just check`). The justfile owns
commands, overlays, dev IDs, worktree isolation, and device detection. Never call `cargo tauri`.

## 2. CRITICAL — mobile is native, not Tauri

There is no Tauri mobile shell and no `cargo tauri ios/android` recipe. Use the
native apps in `apps/ios` and `apps/android` through `just ios-native` / `just android-native`.
Their nested manuals own build, device, release, and test variants. Error 7 launching iOS
usually means a locked phone.

## 3. Monorepo map

- `src/`: shared UI, reactive state, and coordination.
- `packages/editor/`: hot-path TS rules (note filename/tags/images/preview), toolbar and title manifests.
- `crates/`: `-model` (pure note rules, no fs) · `-core` (hashing, E2EE crypto, 3-way merge, path
  safety + atomic files) · `-store` (THE local note engine) · `-sync` (push-first `run_sync`, SSE) ·
  `-license` (the paid-client-license rule: v2 FUTOpay activation, offline verification) ·
  `-search` (Tantivy BM25) · `-ffi` (UniFFI projection; bindings gitignored).
- `apps/`: Tauri desktop, iOS and Android shells, the `futo-notes` CLI.
- `docs/spec/`: behavioral truth; `docs/qa/`: story documents for what only a real
  device can show (a camera, an OS auth sheet, a keychain), each carrying the result of
  the last run and what that run could not prove; `tests/` (unit, Playwright, Puppet
  stories): fixture/oracle systems.
- `release-notes/`: one `v<X.Y.Z>.md` per stable release — the App Store and Play copy (§5).

Generated and gitignored: native bindings/JNI libraries and the editor WASM build. The external sync server
(its own Go repo) receives only client-encrypted opaque blobs; sync tests download the release
pinned in `scripts/sync-server-pin.json`, so no checkout of it is needed here.

## 4. Where logic lives (decision procedure)

1. **Note rule or note-tree mutation?** Rust model/core/store, projected through Tauri or UniFFI;
   never reimplement it in TS, Swift, or Kotlin.
2. **Needed per keystroke?** The only exception is a conformance-locked hot-path TS mirror, reached
   from the app through `src/lib/rules.ts`; Rust remains canonical and `packages/editor/AGENTS.md`
   owns the procedure (§7.3).
3. **View, reactive state, coordination, or shell?** TypeScript/Svelte in `src/`.
4. **Compute-heavy or protocol-shaped?** Rust.
5. **OS capability?** Extend `PlatformFS`; components never branch on platform, never invoke note
   commands or plugin-fs directly. `pnpm run check:platform-discipline` gates `@tauri-apps` imports
   outside `src/lib/platform/` against an allowlist; the rest is review (`pnpm run lint:platform` only
   greps for leftover Electron/Capacitor strings).
6. **Two domain calls in sequence?** Make one atomic Rust workflow, not a shell-side stitch.
   This has no reliable gate: an experiment produced a green check-then-act race that resurrected
   a deleted note. If every caller must remember an ordering invariant, push it down.

Before copying auth, validation, parsing, or cleanup at call sites, find or create its narrow
infrastructure owner.

## 5. Cross-cutting conventions

- **Svelte 5 runes only** (`$state`/`$derived`/`$effect`; module state in `.svelte.ts`). Never
  `svelte/store`, `on:click`, or `createEventDispatcher` — use `onclick=` attributes and callback props.
- Never hand-build note paths: use TS `pathSafety.ts` or Rust `safe_note_path`.
- **Every new user-visible string is a catalog entry.** Authored UI text — labels, headings,
  buttons, placeholders, toasts, errors, accessibility and OS-facing labels — is added to
  `languages/en.json` and read back through the platform's accessor (`localizedText` in TS/Swift/
  Kotlin), never written as a literal at the call site. Every catalog in `languages/`
  translates it in the same change (the `translator` agent); `test:localization-audit`
  blocks otherwise. Exception for now: `cli.*` messages (the command-line client) stay English-only. User data is the opposite rule: note titles,
  filenames, folder names, tags, paths and URLs render verbatim (M2). `languages/README.md` owns
  the naming and placeholder grammar; `pnpm run check:languages` validates the catalogs.
- The note cache (`notesCache` in `src/features/notes/notes.svelte.ts`) is a projection. Apply the
  complete post-commit `LocalNoteMutation`; do not optimistically reconstruct collision or backlink
  outcomes.
- FFI builds (iOS and Android) use the `release-ffi` profile; plain release uses `panic = "abort"`
  and breaks UniFFI unwinding. Errors crossing the boundary are `uniffi::Error` enums.
- Commits use `type(scope): imperative summary` — types `feat|fix|docs|chore|ci|perf|refactor|build|test`,
  scope is a surface or platform. A nontrivial fix's body names the exact failure (pipeline number,
  error string), the root cause, and a `Verified:` line listing the commands run. Migrations and perf
  land as small per-concern commits. Releases: `/release`.
- Push directly to `main` for small changes — bug fixes, tooling, small UI tweaks — after a review by
  a fresh agent that didn't write the code, ideally one from a different model family. For larger
  changes, open an MR. If there are visual changes or new flows, the MR description shows them
  visually, ideally with video when that helps.
- **Releases ship from main** (`docs/release/shipping.md`). The push that adds a
  `release-notes/` file for a new version is a release pipeline: it tests everything, builds the
  signed store artifacts, and waits at the manual `ship` job. `just ship <pipeline>` publishes to
  Play PRODUCTION, App Store review (auto-release on approval), the GitLab release and F-Droid,
  and creates the `vX.Y.Z` tag; a hand-pushed stable tag publishes nothing (except on a commit
  from before this flow, whose old configuration published on tags). The notes file is the
  only source of the copy store users read; `check:release-notes` checks it in the pipeline's
  first minute. Format and limits (App Store 4000 / Play 500): `release-notes/README.md`; verify
  with `just release-notes-check`.
- Repo-tooling friction (dead-end tool call, stale doc, broken recipe, missing helper) is a
  **papercut**: file it without stopping the task, `papercuts add "<what you hit>" --tag <area>`.
  Product bugs and spec gaps are never papercuts. Full procedure: `docs/agents/papercuts.md`.
- `.claude/settings.json` wires the hooks CONTRIBUTING.md §4 lists. None enforces M24, M25, or the
  stash rule at runtime, so follow them by hand: never `git stash` outside the primary checkout —
  refs/stash is shared by every worktree of this repo, so a pop can restore a parallel lane's
  work-in-progress over yours. Sessions open with `just orient`; agent worktrees come from `just wt new
  <name>`. When its MR merges, remove that worktree in the same session: release its devices
  (`just qa-release`), then from the primary checkout `git worktree remove <path>` (no `--force`:
  git refuses a dirty tree) and `git branch -D <branch>` once `git merge-base --is-ancestor <branch>
  origin/main` holds.
  `just wt gc` only sweeps what was forgotten; never `--apply` it to clean up your own, since it
  also removes other sessions' clean worktrees that are merged or were pushed over a day ago.

## 6. Named mistakes — and the rule that prevents each

These are observed failures, not generic advice.

### A. Data and render safety (CRITICAL)

- **M1 — Gated render.** Flip `initialized = true` synchronously; start all I/O un-awaited and
  apply results reactively. A scan may delay content, never the shell. Native uses background I/O
  plus `hasBootstrapped` to distinguish loading from empty.
- **M2 — Title transformation.** "Improving" a filename into a title (case, dash→space).
  **The filename is the title:** `"grocery list.md"` → `"grocery list"`; sanitizing only removes
  filesystem-breaking characters. Never prettify filenames, even when asked plausibly. A measured
  agent without this rule shipped the change and edited the spec to bless it. Say no and cite M2.
- **M3 — Dev touches prod data.** Desktop/iOS dev use `com.futo.notes.dev` + `~/Documents/fake-notes`
  (release: `com.futo.notes` + `~/Documents/futo-notes`); Android package storage uses `.dev` and
  DEVICE mode uses `FUTO Notes Dev`. The TS resolver MUST delegate to Rust
  `resolve_default_notes_root`, because `documentDir()` looks identical in dev and release — resolve
  it in JS and dev silently points at prod. Never weaken these independent guards or the
  `FUTO_NOTES_DATA_DIR` test override.
- **M4 — Piecemeal reset.** Stop live sync, reset disk plus every module cache/watermark, and prefer
  a webview/process reload over trusting partial invalidation.
- **M5 — Background jank.** Typing is sacred: only sanctioned hot-path TS runs per keystroke;
  saves, indexing, and sync stay in the background.

### B. The single-source rule

- **M6 — Reimplemented note rule.** Rust owns the domain. The only TS mirrors live in
  `packages/editor` behind conformance fixtures; never add Swift/Kotlin copies.
- **M7 — One-sided rule edit.** Change canonical Rust + TS, update the hand-reviewed
  `tests/conformance/*` goldens, pass the differential lock, and test both consumers;
  `packages/editor/AGENTS.md` owns the procedure.
- **M8 — Generated-file edit.** Edit the registered source of truth and regenerate; never hand-edit
  `ToolbarSpec.*`/`TitleSpec.*` or uniffi bindings/JNI libs. Regenerate with
  `just toolbar-spec` / `just title-spec` / `scripts/build-rust-ios.sh` (and its
  android sibling).
- **M9 — Stale FFI bindings.** Rebuild Rust bindings (`just build-rust-ios` /
  `just build-rust-android`) before native testing. `just *-native` does; direct Xcode/Gradle
  does not.
- **M10 — Toolbar contract drift.** `toolbar.ts` owns the shared item manifest. Mobile
  dispatches through Rust editor sessions; desktop toolbar behavior belongs in the desktop
  editor's `FormatToolbar.svelte`/`formats.ts` (engine commands), never a shell.

### C. CI and release (the single most-churned area of this repo)

- **M11 — Silent green.** A job that misses its purpose fails red; assert outputs/counts, never mask
  failure with `-f`, `|| true`, or special-case success.
- **M12 — CI path assumptions.** Use `$CI_PROJECT_DIR`-anchored paths and verify cleanup effects;
  `cd` persists across GitLab script lines.
- **M13 — Untested release job.** A job that only runs in release or tag pipelines first runs on
  release day: exercise it before then, propagate secrets into nested VMs, and upload caches
  `when: always`. Use `/ci-doctor`.
- **M14 — Missing release dependency.** Every new test job enters `release:gate.needs` in the same
  commit or it cannot block publication. Deliberate exceptions: `test:audit` and
  `test:puppet-gates` are non-blocking by design (docs/architecture-gates.md).
- **M15 — Loosening instead of diagnosing.** Wait on conditions, not sleeps; avoid exact
  cross-platform UI strings. A second timeout bump means stop and root-cause.
- **M16 — Landed artifacts/debugging.** Gitignore generated paths before building, inspect status,
  and never land temporary instrumentation.

### D. Fix and verification discipline

- **M17 — Fixed 1 of N.** Search every sibling occurrence; centralize or fix all.
- **M18 — Done after compile.** Run the owning layer's complete chain (§7) and report results.
- **M19 — Spec drift.** Read and update `docs/spec/<area>.md` with behavior; use `/spec-sync`.
- **M20 — Wrong build directory.** Run builds from repo root through `just`: `pnpm run dev` uses
  localhost APIs while `pnpm run build` points at production endpoints, and `cargo build` needs a
  repo-root `dist/` to exist (`mkdir -p dist`).

### E. Platform traps (things that lie to you)

M21–M27 live in `docs/agents/platform-traps.md`: read it before driving an app with synthetic
input, trusting Playwright for WebView2/iOS, signing an updater artifact, sending OS-level input,
killing a process, gating code on `cfg`, or writing invisible characters.

## 7. Quality bar per deliverable

A **regression** (behavior that worked, or that the spec already promised) gets a test that fails
before the fix. A **requested change** (the user or a spec edit redefines correct) gets its spec line
rewritten and, only where the rule is likely to break again, a test written after the change. Keep
the suite lean: extend an existing test before adding a file, and reach for an Android/iOS UI test
only when no core test can observe the behavior (touch, IME, drawing). Parallel fix lanes fix, check
once on device, and commit; the full suites run once, on the merged branch. Report commands and results.

| ID       | Change           | Required chain                                                                                           |
| -------- | ---------------- | -------------------------------------------------------------------------------------------------------- |
| **7.1**  | UI/Svelte        | `src/AGENTS.md`                                                                                          |
| **7.2**  | Desktop editor   | `src/AGENTS.md`                                                                                          |
| **7.3**  | Note/editor rule | `packages/editor/AGENTS.md` + both Rust/TS consumers + `just test-rust` (goldens + TS↔Rust differential) |
| **7.4**  | Rust core/Tauri  | nearest crate or `apps/tauri/AGENTS.md`                                                                  |
| **7.5**  | Sync             | `crates/futo-notes-sync/AGENTS.md`; preserve push-first                                                  |
| **7.6**  | iOS              | `apps/ios/AGENTS.md`                                                                                     |
| **7.7**  | Android          | `apps/android/AGENTS.md`                                                                                 |
| **7.8**  | CI               | `/ci-doctor`; an MR pipeline runs only the short checks, so watch the main push after merge              |
| **7.9**  | Any regression   | failing regression first, then owner chain                                                               |
| **7.10** | Before main      | `just check` + a fresh-agent review (§5); `just prepush` for broad/risky work                            |

## 8. Testing map

The justfile is the command authority; the nearest nested manual maps changes to recipes.
`just check` is the normal umbrella, scoped to what your branch changed (it prints its plan; config
changes or an empty diff run everything); `just check-full` runs every step, and `just prepush` is
the environment-dependent maximal chain.
Run `just build` rather than hand-piping `tsc`/`vite build` through `head`/`tail`: the recipe sets
`pipefail` so a failing build still exits non-zero, while a hand-rolled pipe swallows it (M11).

## 9. Driving the real apps

**`just puppet` is the ONE way to act on and read a running debug app.** Any task about what the
app does starts here, before reading source or delegating a search: **load the `puppet` skill
first**. Use `/verify` for build, install and per-platform mechanics. Claim QA devices and never
touch an unclaimed one. WebView2 requires `scripts/win-vm/`.

## 10. Behavioral spec — source of truth

`docs/spec/` states cross-platform behavior once. Read/update the area file with behavior; record
divergence as an inline `> **Gap:**` note in that same file — the notes are the source of truth and
there is no generated index, so list them with `rg '> \*\*Gap' docs/spec/`.
**Exception: `docs/spec/editor.md` carries no `> **Gap:**` notes and no separate record of them**
(maintainer decision #264, commit 8b4cac8c, 2026-10-06) — it states what the editor does; do not add one.
`docs/spec/README.md` owns the line conventions (one behavior per line, platform tags, `→ path`
authority refs); `docs/spec/AGENTS.md` and `/spec-sync` own the verification workflow.

## 11. When uncertain

Resolve from spec → fixtures → canonical Rust → `git log` + `docs/learnings/` → nearest manual.
**Archive rule:** a plan or learning is deleted in the commit that ships or obsoletes it; git history is
the archive; code never cites `docs/plan` paths. Find
the existing pattern; do not invent one. **Act without asking** on reversible in-repo work: fixes,
tests, refactors within a layer, running suites, dev builds/installs, spec edits that record
verified behavior, and force-pushing a feature branch (`--force-with-lease`, never bare `--force`).
Put choices to the user as numbered options in plain text (1A/1B/2A), never a picker
(`AskUserQuestion`): the maintainer cannot arrow-key it, and pickers cost 85 minutes of blocked
wall-clock in one month of transcripts.

**Stop and ask first — exact list:**

1. Anything under `keys/`, signing keys, or the updater trust boundary (M23).
2. Weakening a CRITICAL guard: dev/prod data, push-first, release gate, dep guard, hash/crypto.
3. Real-data destruction or expensive local state: the user's `~/Documents/futo-notes`, the prod
   server, force-pushing `main`, deleting tags, dropping DBs you did not create, or a recursive delete
   outside your scratchpad — gitignored ≠ disposable, and `target/` is a 31GB rebuild. Cleanup
   removes only paths the script itself created, never a computed ancestor: `rmSync(rel.split('/')[0])`
   ate a worktree's `target/` and the then-tracked `factory/`.
4. Publishing: posting to Zulip, F-Droid, and **`just ship <pipeline>` (pressing a release
   pipeline's `ship` job) — it publishes straight to Play production and Apple review, not to a
   testing track**. Ask with that pipeline's ID, version and commit. Merging a release commit
   and `just release-build` publish nothing.
5. Changing specified intent rather than closing a Gap.
6. Sync payload or `AppState` schema changes.

After two failed approaches, stop, write competing hypotheses, and run the cheapest discriminator;
two strikes on the same fix means re-diagnosing with another model (`/codex:rescue`). If evidence
contradicts the task premise, report it before acting.

## 12. Drift watchlist (same logic in ≥2 places — move in lockstep)

**`scripts/drift-registry.json` is the watchlist** (`just check-drift`, deny-by-default); touch all copies
of an entry in one commit. `unlocked` entries, the M3 split, note sort order: `docs/agents/drift-watchlist.md`.

## 13. Own the E2E experience

For demos/migrations, own client + server + data + launcher until the user sees the result.
