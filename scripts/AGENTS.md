# AGENTS.md — scripts/

Everything the justfile actually runs: architecture gates, code generators, build and release
steps, QA device tooling, and CI helpers. **The justfile is the invocation authority** — add a
recipe for a new script rather than teaching people a raw `node` invocation. Every script's
header comment is its spec, and several of them explain a specific past failure; read the header
before changing behavior.

## Categories

- **Gates** (`check-*.mjs`, `drift-check.mjs`): deny-by-default checks. Most are wired into
  `pnpm run check:arch-gate:portable`, which is what CI's mandatory test job runs (`check:arch-gate`
  adds the Rust-side sync-contract test locally); `package.json` owns that
  membership to keep local and CI gate membership in one place. CI installs pinned `just` through
  `ci/install-just.sh` before the docs checker, which reads its JSON command metadata.
  `check-rust-dependency-boundaries.mjs` is the exception — it needs `cargo metadata`, so it runs only in CI's Rust workspace job.
  `language-catalogs.mjs` is a gate too but does not match that filename pattern: it backs
  `pnpm run check:languages`, which every new user-visible string must pass, and its `--audit` mode
  backs the blocking `test:localization-audit` CI job. Neither is in
  `check:arch-gate`, so check the membership before assuming a local `just check` covered your
  change.
- **Generators**: `gen-toolbar-spec.ts` and `gen-title-spec.ts` each take
  `--write` and `--check`, so the same script both regenerates and gates.
  `generate-native-language-resources.mjs` takes `--android` / `--ios` / `--all` instead and is
  driven by the native builds. All three write files nobody may hand-edit (AGENTS.md M8).
- **Build and release** (`build-rust-{ios,android}.sh`, `release-build.mjs`, `patch-appimage.mjs`,
  `verify-updater-signature.mjs`, `build-updater-manifest.mjs`, `publish_playstore.py`).
- **QA and device tooling** (`qa.mjs`, `qa-target.mjs`, `qa-shot.mjs`, `android-drive.mjs`,
  `describe-ios-ui.mjs`, `tauri-dev.mjs`, `win-vm/`).
- **CI helpers** (`ci-*.sh`, `ci-cargo-cache-freshness.mjs`, `ci-cirrus-cache-mtimes.mjs`, `remote-test.mjs`).
  The `ci-*` ones run inside CI images/Tart VMs that have no `just`, so they get no recipe.
- **Shared** (`lib/`): `slot.mjs` derives every per-worktree port and device slot; `sync-server.mjs`
  runs the pinned sync-server release; `spawn-result.mjs` normalizes child-process results.

## Rules

The root manual's M11 (silent green), M12 (CI path assumptions), M24 and M25 (QA input and pattern
kills) all land hardest here; it is loaded every session, so this file adds only what is specific
to writing a script in this directory.

- **A gate that can be green while a violation exists is worse than no gate.** The gates themselves
  have been the culprit five separate times — the history is in `gate-redproofs.mjs`'s header.
  Adding or changing one means adding a red-proof there and running `node scripts/gate-redproofs.mjs --include-cargo`. It
  proves both directions: green on a pristine checkout, and red on one seeded violation _with the
  violation named in the output_, because an exit code alone also fires when the gate crashes on a
  missing module.
- **A new allowlist entry is a decision, not a fix.** `command-reachability-allowlist.json`,
  `platform-discipline-allowlist.json`, `qa-input-safety-allowlist.json` and `drift-registry.json`
  each carry a written justification per entry (`drift-registry.json` calls its field
  `description`), and a stale entry fails its own gate. Widening one to get green is the thing the
  gate exists to make visible.
- **Cleanup deletes only paths the script itself created**, never a computed ancestor.
- **Device and process safety is enforced, not advisory.** `check-qa-input-safety.mjs` scans every
  instruction surface in the repo, including this file, and `qa-target.mjs` is the only sanctioned
  way to turn a port or PID into something you may drive. Read their headers before working around
  either — each one exists because of a specific incident.

## Testing

Most scripts have a co-located `*.test.mjs`. They are Vitest files, which `node --test` cannot
run; name them to `just test-unit`. `vitest.config.ts` includes `scripts/**/*.test.mjs`,
so `just check-full` (via `pnpm run test:full`) and a bare `just test-unit` run all of them; `just check`
runs the ones a change reaches through imports, plus every test that reads files directly.

Vitest runs with `TMPDIR` pointed at one fresh directory (`lib/vitest-tmp-guard.mjs`) and fails the run
if a test leaves anything in it. Make a test's temp directory with `tempDir(prefix)` from
`lib/test-temp-dirs.mjs`, which removes it after the file's tests.

```bash
just test-unit scripts/qa-target.test.mjs   # only the tests you name
node scripts/gate-redproofs.mjs --include-cargo   # only when you changed a gate
just arch-gate            # the focused checks CI's mandatory job runs
```
