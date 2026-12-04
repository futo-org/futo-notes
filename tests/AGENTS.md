# AGENTS.md — tests/

`*.spec.ts` are Playwright (not `just test-unit`, which is Vitest); `conformance/` and `localization/cases.json` are hand-reviewed cross-language goldens; `*.mjs` harnesses drive real apps and devices and can leave state behind.

## Playwright

- Put a shard flag straight after the script name (`pnpm run test:e2e:rest --shard=2/3`): after `--`, pnpm forwards the separator and Playwright quietly runs the whole suite.
- Playwright wipes its output directory every run; set `PW_RUN_ID=before`/`after` to keep runs side by side.
- A Chromium pass proves nothing about WebKit, and no Playwright pass proves WebView2 (`scripts/win-vm/`) or a real iOS keyboard.

## Goldens

Never edit a golden to make a run green: editing one means a human decided the intended behavior changed. `packages/editor/AGENTS.md` owns the edit procedure.

## Real-app harnesses

- `just test-cross-platform` with no reachable Android device prints a loud SKIP and runs desktop-only: read the output.
- `just test-android-storage` **clears the debug app's data**: claim a pool device first.
- `desktop-smoke.mjs --notes-dir` must be the driven app's isolated vault, never a real one.
- After a story, assert with `lib/vaultInvariant.mjs` (exactly the requested content, no unrequested conflict copies), not a screenshot.
- Run portable suites on the Linux box (`node scripts/remote-test.mjs <recipe>`, `just remote-sync`), keeping the Mac for work only it can do.
