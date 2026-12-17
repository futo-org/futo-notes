# Rules reference

Code comments, CI files and skills cite rules by name: M1–M27 and sections §4–§12. This file defines
them. It is read on demand, not loaded into every session. `AGENTS.md` wins on any conflict; the
section numbers match the AGENTS.md they were first written in, so existing citations resolve. Recurring tooling friction that no recipe or check can say is in `docs/tooling-traps.md`.

## 4. Where logic lives (decision procedure)

1. **Note rule or note-tree mutation?** Rust model/core/store, projected through Tauri or UniFFI;
   never reimplement it in TS, Swift, or Kotlin.
2. **Needed per keystroke?** Still Rust. The desktop page runs the note rules as a small wasm build
   (`crates/futo-notes-rules-wasm`) that `src/lib/rules.ts` loads synchronously; the phones call
   them through UniFFI. No language holds a copy; `tests/conformance/README.md` owns the procedure
   (§7.3).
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
  land as small per-concern commits. Releases: `.claude/skills/release/SKILL.md`.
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
  Product bugs and spec gaps are never papercuts. `papercuts --help` lists the rest.
- Claude Code's command hook (`scripts/hooks/command-guard.mjs`) refuses the common stash and
  kill-by-name forms; every other agent follows these by hand. Never `git stash` outside the primary checkout —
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
  it in JS and dev silently points at prod. A CHOSEN folder (desktop, Android) is guarded by the
  `.futo-notes-owner` mark each build writes in it: a dev build refuses a production-marked folder,
  or one with a production mark anywhere above or below it, checked on every open
  (`futo_notes_core::files::folder_owner`, mirrored by Android `FolderOwner`). A production build is
  never refused by a mark, and no build overwrites the other kind's mark. A dev-identifier build uses
  `fake-notes` even in release mode (the localdev build). Never weaken these independent guards or the `FUTO_NOTES_DATA_DIR` test override.
- **M4 — Piecemeal reset.** Stop live sync, reset disk plus every module cache/watermark, and prefer
  a webview/process reload over trusting partial invalidation.
- **M5 — Background jank.** Typing is sacred: only sanctioned hot-path code runs per keystroke;
  saves, indexing, and sync stay in the background.

### B. The single-source rule

- **M6 — Reimplemented note rule.** Rust owns the domain and holds its only copy: the desktop page
  reaches it as wasm through `src/lib/rules.ts`, the phones through UniFFI. Never add a TS, Swift
  or Kotlin copy.
- **M7 — One-sided rule edit.** Change the Rust rule and its hand-reviewed `tests/conformance/*`
  goldens in the same commit, and test the consumers that call it (the page through `$lib/rules`,
  the phones through UniFFI); `tests/conformance/README.md` owns the procedure.
- **M8 — Generated-file edit.** Edit the registered source of truth and regenerate; never hand-edit
  `packages/editor/src/wasmPayloads.d.ts` or uniffi bindings/JNI libs. Regenerate with
  `just editor-payload-types` / `scripts/build-rust-ios.sh` (and its android sibling).
- **M9 — Stale FFI bindings.** Rebuild Rust bindings (`just build-rust-ios` /
  `just build-rust-android`) before native testing. `just *-native` does; direct Xcode/Gradle
  does not.
- **M10 — Toolbar contract drift.** `crates/futo-notes-editor/src/host/toolbar_manifest.rs`
  owns the shared item manifest; every shell reads it from Rust. Mobile dispatches through Rust
  editor sessions; desktop toolbar behavior belongs in the desktop
  editor's `FormatToolbar.svelte`/`formats.ts` (engine commands), never a shell.

### C. CI and release (the single most-churned area of this repo)

- **M11 — Silent green.** A job that misses its purpose fails red; assert outputs/counts, never mask
  failure with `-f`, `|| true`, or special-case success.
- **M12 — CI path assumptions.** Use `$CI_PROJECT_DIR`-anchored paths and verify cleanup effects;
  `cd` persists across GitLab script lines.
- **M13 — Untested release job.** A job that only runs in release or tag pipelines first runs on
  release day: exercise it before then, propagate secrets into nested VMs, and upload caches
  `when: always`. Use `.claude/skills/ci-doctor/SKILL.md`.
- **M14 — Missing release dependency.** Every new test job enters `release:gate.needs` in the same
  commit or it cannot block publication. Deliberate exceptions: `test:audit` and
  `test:puppet-gates` are non-blocking by design (`scripts/release-gate-needs.test.mjs` lists them).
- **M15 — Loosening instead of diagnosing.** Wait on conditions, not sleeps; avoid exact
  cross-platform UI strings. A second timeout bump means stop and root-cause.
- **M16 — Landed artifacts/debugging.** Gitignore generated paths before building, inspect status,
  and never land temporary instrumentation.

### D. Fix and verification discipline

- **M17 — Fixed 1 of N.** Search every sibling occurrence; centralize or fix all.
- **M18 — Done after compile.** Run the owning layer's complete chain (§7) and report results.
- **M19 — Spec drift.** Read and update `docs/spec/<area>.md` with behavior; `docs/spec/README.md` owns the conventions.
- **M20 — Wrong build directory.** Run builds from repo root through `just`: `pnpm run dev` uses
  localhost APIs while `pnpm run build` points at production endpoints, and `cargo build` needs a
  repo-root `dist/` to exist (`mkdir -p dist`).

### E. Platform traps (things that lie to you)

- **M21 — Synthetic input/stale screenshot.** DOM `click()` misses Svelte handlers; synthetic
  key events insert no text, so editor input rules never fire (key commands still do): type with
  `just puppet type`; unfocused Android throttles frames; iOS 26 nav items evade a11y taps, and
  `axe gesture`/`axe tap` report success while doing nothing. Suspect the tool before the app,
  and **never record a spec gap from one tool's silence**; mechanics live in
  `.claude/skills/verify/references/ios.md` + `android.md`.
- **M22 — Wrong browser.** Playwright cannot prove WebView2 or real iOS keyboard behavior. Use the
  Windows VM/device.
- **M23 — Updater signing order.** The detached `.sig` must be the LAST touch on artifact bytes —
  after patching/notarization/Authenticode. Read `docs/release/updater.md` and `keys/README.md`, and
  rehearse locally with `node scripts/release-build.mjs e2e`; localdev signatures must never verify
  in production.
- **M24 — QA input hit the production app.** OS-level input (UI scripting, synthetic clicks and keys)
  goes to the FOCUSED window, and every build shares the binary name — so a name/PID lookup sent
  real keystrokes into the user's live vault. Resolve any desktop QA target ONLY through
  `scripts/qa-target.mjs`, and drive the webview bridge, never the window server.
- **M25 — Pattern kill across worktrees.** A kill by process name (vite, the Tauri dev
  supervisor) reaches every checkout on the machine, and fails silently as a wrong answer: the peer gets an orphan that still
  serves its bridge but never rebuilds, or a screenshot of a dead dev server instead of a test
  failure. Terminate by identity only — `just qa-target kill`, the PID/process group you started, or
  a port from `just ports` — never by process name. `just check-qa-input-safety` enforces it.
- **M26 — Untested platform branch.** A cfg-gated implementation whose tests are gated to
  the OTHER cfg ships to the only platform that runs it with nothing having executed it, and a
  green `just check` says nothing about it. github#48: the `cfg(not(unix))` vault filesystem
  answered "parent folder missing" with an I/O error instead of absence for three releases, so
  every note synced into a folder a Windows client did not have yet failed forever. A branch that
  needs no platform APIs to RUN (plain `std::fs`) gets compiled under `cfg(test)` everywhere and
  held to the shipped branch's rules — `crates/futo-notes-core/src/files/vault_fs/contract_tests.rs`
  stamps one rule set over both implementations.
- **M27 — Invisible characters through Write/Edit.** The file tools normalize exotic whitespace
  (U+0085, U+205F) to plain spaces, so a script whose map keys were those characters lost them and a
  `split('')` destroyed an 1100-line file. Write non-printable characters as ASCII escapes
  (`\u0085`), never literally.

## 7. Quality bar per deliverable

A **regression** (behavior that worked, or that the spec already promised) gets a test that fails
before the fix. A **requested change** (the user or a spec edit redefines correct) gets its spec line
rewritten and, only where the rule is likely to break again, a test written after the change. Keep
the suite lean: extend an existing test before adding a file, and reach for an Android/iOS UI test
only when no core test can observe the behavior (touch, IME, drawing). Parallel fix lanes fix, check
once on device, and commit; the full suites run once, on the merged branch. Report commands and results.

| ID       | Change           | Required chain                                                                                                     |
| -------- | ---------------- | ------------------------------------------------------------------------------------------------------------------ |
| **7.1**  | UI/Svelte        | `just check` (it prints the steps it picked for your diff)                                                         |
| **7.2**  | Desktop editor   | `just check`; drive it with `just puppet` before calling it done                                                   |
| **7.3**  | Note/editor rule | `tests/conformance/README.md` + `just test-rust` (goldens) + the consumers that call it (`$lib/rules`, UniFFI)     |
| **7.4**  | Rust core/Tauri  | `just check` (`just test-rust-full` for workspace-wide changes)                                                    |
| **7.5**  | Sync             | `just check` + `just test-cross-platform`; preserve push-first                                                     |
| **7.6**  | iOS              | `just ios-native`; `.claude/skills/verify/references/ios.md`                                                       |
| **7.7**  | Android          | `just android-native`; `.claude/skills/verify/references/android.md`                                               |
| **7.8**  | CI               | `.claude/skills/ci-doctor/SKILL.md`; an MR pipeline runs only the short checks, so watch the main push after merge |
| **7.9**  | Any regression   | failing regression first, then owner chain                                                                         |
| **7.10** | Before main      | `just check` + a fresh-agent review (§5); `just prepush` for broad/risky work                                      |

## 8. Testing map

The justfile is the command authority.
`just check` is the normal umbrella, scoped to what your branch changed (it prints its plan; config
changes or an empty diff run everything); `just check-full` runs every step, and `just prepush` is
the environment-dependent maximal chain.
Run `just build` rather than hand-piping `tsc`/`vite build` through `head`/`tail`: the recipe sets
`pipefail` so a failing build still exits non-zero, while a hand-rolled pipe swallows it (M11).

## 9. Driving the real apps

**`just puppet` is the ONE way to act on and read a running debug app.** Any task about what the
app does starts here, before reading source or delegating a search: **read `.claude/skills/puppet/SKILL.md`
first**. `.claude/skills/verify/SKILL.md` covers build, install and per-platform mechanics. Claim QA devices and never
touch an unclaimed one. WebView2 requires `scripts/win-vm/`.

## 10. Behavioral spec — source of truth

`docs/spec/` states cross-platform behavior once. Read/update the area file with behavior; record
divergence as an inline `> **Gap:**` note in that same file — the notes are the source of truth and
there is no generated index, so list them with `rg '> \*\*Gap' docs/spec/`.
**Exception: `docs/spec/editor.md` carries no `> **Gap:**` notes and no separate record of them**
(maintainer decision #264, commit 8b4cac8c, 2026-10-06) — it states what the editor does; do not add one.
`docs/spec/README.md` owns the line conventions (one behavior per line, platform tags, `→ path`
authority refs).

## 11. When uncertain

Resolve from spec → fixtures → canonical Rust → `git log` + `docs/learnings/`.
**Archive rule:** a plan or learning is deleted in the commit that ships or obsoletes it; git history is
the archive; code never cites `docs/plan` paths. Find
the existing pattern; do not invent one. **Act without asking** on reversible in-repo work: fixes,
tests, refactors within a layer, running suites, dev builds/installs, spec edits that record
verified behavior, and force-pushing a feature branch (`--force-with-lease`, never bare `--force`).
Put choices to the user as numbered options in plain text (1A/1B/2A), never a picker
(`AskUserQuestion`): the maintainer cannot arrow-key it, and pickers cost 85 minutes of blocked
wall-clock in one month of transcripts.

**Stop and ask first:** the list in `AGENTS.md`.

After two failed approaches, stop, write competing hypotheses, and run the cheapest discriminator;
two strikes on the same fix means re-diagnosing with another model (for example Codex). If evidence
contradicts the task premise, report it before acting.

## 12. Drift watchlist (same logic in ≥2 places — move in lockstep)

**`scripts/drift-registry.json` is the watchlist** (`just check-drift`, deny-by-default); touch all copies
of an entry in one commit. The M3 split is in AGENTS.md.
