# Platform traps (things that lie to you)

- **M21 — Synthetic input/stale screenshot.** DOM `click()` misses Svelte handlers; unfocused Android
  throttles frames; iOS 26 nav items evade a11y taps and `axe tap` reports success while doing nothing.
  Suspect the tool before the app; **never record a spec gap from one tool's silence**. Mechanics:
  `/verify` `references/ios.md` + `android.md`.
- **M22 — Wrong browser.** Playwright cannot prove WebView2 or real iOS keyboard behavior; use the
  Windows VM/device.
- **M23 — Updater signing order.** The detached `.sig` must be the LAST touch on artifact bytes (after
  patching/notarization/Authenticode). Read `docs/release/updater.md` and `keys/README.md`; rehearse
  with `node scripts/release-build.mjs e2e`; localdev signatures must never verify in production.
- **M24 — OS-level input hits the FOCUSED window** and every build shares a binary name, so a lookup
  once typed into the live vault. Resolve QA targets only via `scripts/qa-target.mjs`
  (`just check-qa-input-safety` lints docs).
- **M25 — Never kill by process name** across worktrees; the command-guard hook refuses it. Use
  `just qa-target kill`, your PID, or a port from `just ports`.
- **M26 — Untested platform branch.** A cfg-gated implementation whose tests are gated to the OTHER cfg
  ships unexecuted (github#48: `cfg(not(unix))` vault fs returned an I/O error for "parent missing" for
  three releases). A branch needing no platform APIs (plain `std::fs`) compiles under `cfg(test)`
  everywhere and shares one rule set: `crates/futo-notes-core/src/files/vault_fs/contract_tests.rs`.
- **M27 — Invisible characters** are caught by `check-repo-rules` in source; Write/Edit still
  normalize U+0085/U+205F to spaces, so write them as `\u0085` escapes.
