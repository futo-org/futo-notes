# Justfile notes

`just --list` is the command authority. One section per recipe whose rationale does not fit its doc
line (recipe comments point here by name).

## positional-arguments

`just` re-splits a variadic `*args` through `sh -c`: the label `'Connect & Sync'` ran `node ... Connect`
in the background (pc_9b7fd5dba746). Recipes forwarding user text (label, test pattern, path) pass
`"$@"`; flag-only recipes interpolate `{{args}}`.

## CI image pins

Pin the top-level `Digest:` of `docker buildx imagetools inspect <image>` only after confirming an OCI
index / manifest list with the needed platforms. `docker manifest inspect -v` child descriptors pin one
platform. Keep intentional platform-specific pins; CI lint cannot prove architecture coverage.

## rust-lint

Print macros and `dbg!` are denied (`[workspace.lints]`): they panic once stdout/stderr is gone and the
desktop release profile aborts, so shipped code logs via `futo_notes_core::log_to_stderr!`. Only
lib/bin targets on the host are linted; code behind another platform's cfg goes unchecked.

## tauri-build

`NO_STRIP=true`: linuxdeploy's old `strip` cannot read `.relr.dyn` from newer binutils. Local-only; CI
(ubuntu:22.04) is unaffected.

## build-ios-native / test-ios-native* (simulator destination)

`build-ios-native` uses the generic simulator destination (arm64 + x86_64; `build-rust-ios.sh` lipos a
universal slice). `test-ios-native*` use a concrete `id=$SIM` (one arm64 slice, no `EXCLUDED_ARCHS`) and
ad-hoc sign so the test host keeps its keychain entitlement. `test-ios-native` re-enables simulator
accessibility afterwards: the UI tests switch it off and the puppet listener needs it.

## sim-boot (SHOW=1)

Does not foreground `Simulator.app`: that drags whoever is typing to another space. Pass `SHOW=1` to
watch, or to measure anything awaiting a frame (an occluded window suspends rendering).

## prepush (--retries=1)

Local Playwright timeout is 30s (CI 90s); one retry absorbs slow-navigation flakes. A test that only
passes on retry is a real bug, not environment noise.

## deploy-deb / deploy-rpm

Both stop every running FUTO Notes before overwriting `/usr/bin` (the one sanctioned pattern kill,
pinned in `scripts/qa-input-safety-allowlist.json`). That is a single-checkout install step, not a QA
cleanup template; QA uses `just qa-target kill`.

`deploy-rpm` uses `rpm -U --force`, not dnf: `dnf reinstall` exits 0 installing nothing when the
installed version differs, which kept a stale binary for 20 days. It then compares the package's
recorded sha256 with the binary on disk; `target/release/futo-notes-tauri` is the wrong reference (the
bundler strips it).

## test-sync-integration

`server_integration.rs`/`sse_live.rs` need a DEV-mode server; `hosted_stack.rs` needs the hosted test
stack (`node scripts/lib/hosted-stack.mjs source` says which source is available; otherwise the
in-test stub in `just test-sync` covers it).

## check-node-modules

A fresh worktree's first JS recipe dies with `Command "tsx" not found`, which names a binary, not the
missing install (pc_40406aa84bc1). `check` is a gate, so it deliberately does not depend on
`node-deps` (which self-installs): the guard refuses and prints the command, never mutates. It also
verifies every `patchedDependencies` patch is applied in every installed copy, because an incremental
`pnpm install` can link an unpatched `<pkg>_patch_hash` directory that CI's fresh install never shows.
Recovery: `rm -rf node_modules && pnpm install`.

## test-sync timeouts

`just test-sync` runs under a pinned nextest (`scripts/cargo-nextest-pin.json`); a missing or wrong
version fails before testing, never falling back to unbounded Cargo.

## release-notes-check

`release-notes/vX.Y.Z.md` is the only source of store copy and adding it to main starts the release
pipeline (`docs/release/shipping.md`); run before merging the release commit.

## qa-shot

Captures the window where it lives (`screencapture -l <id>`) with no space switch or focus steal.
Refuses targets `scripts/qa-target.mjs` cannot verify as a debug build of this worktree (M24). Frame
and paint probes still need a genuinely visible window.

## qa-server

Pinned release in password mode. The hosted service is a separate stack:
`node scripts/lib/hosted-stack.mjs up|down`.

## deploy-android

Release signing needs gitignored `apps/android/keystore.properties`; the recipe refuses without it
(an unsigned APK cannot install). `play` installs the exact release bytes Play will review (an AAB
cannot be adb-installed). Not removable: `scripts/premerge-test-parity-mobile.test.mjs` requires
`deploy-android flavor="direct":`.

## check-puppet-verbs / check-puppet-first

Both warn rather than block: CI runs them in `test:puppet-gates` (`allow_failure`;
`docs/architecture-gates.md`). Allowlists: `scripts/puppet-verbs-allowlist.json`,
`scripts/puppet-controls-allowlist/<platform>.json`, `scripts/puppet-first-allowlist.json`; a
surface the verbs cannot reach is marked `<!-- check-puppet-first: <why> -->`. Cause: five pilot
agents given a bug report and the in-repo CLI docs; one used it, once.

## puppet

Target comes from `FUTO_PUPPET_TARGET` (`desktop` default, `ios`, `android`), never flags. The recipe
execs the built binary while a stamp (written before the build, naming this checkout) proves it
current; `cargo run` spent 0.4-0.7 s per call deciding nothing changed. It is one line, not a shebang
script: a shebang recipe costs ~35 ms more.

## Removed recipes

Cut 2026-09 for zero use. Run directly.

- `tauri-prod` (desktop dev against PRODUCTION endpoints; the one sanctioned direct `cargo tauri`):

  ```bash
  pnpm run build
  cd apps/tauri && WINIT_UNIX_BACKEND=wayland GDK_BACKEND=wayland WEBKIT_DISABLE_DMABUF_RENDERER=1 cargo tauri dev --config src-tauri/tauri.prod.conf.json
  ```

- `updater-localdev`: `node scripts/release-build.mjs e2e`.
- `audit`: `node scripts/audit.mjs [--fix]` (also CI's `test:audit`).
- `gate-redproofs`: `node scripts/gate-redproofs.mjs --include-cargo` (manual, when changing a gate).
- `remote*` wrappers: call `node scripts/remote-test.mjs` directly (`--doctor`, `<recipe>`, `check`,
  `test-rust-full`, `build-android-native`, `test-android-native`); flags precede the recipe name;
  see `docs/remote-testing.md`.
