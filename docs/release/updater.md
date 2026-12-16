# Desktop in-app updater — release, CI & signing

The desktop app self-updates via the Tauri updater plugin: the client polls an
endpoint, downloads a minisign-signed artifact, verifies it against the pubkey
baked into the build, swaps, and relaunches. The *behavior* (update banner,
Settings → Updates, the "automatically check" toggle) is specced in
`docs/spec/app.md` + `docs/spec/settings.md`; the keys and trust boundary live
in `keys/README.md`. This doc covers the build/release/CI wiring.

## Profile-based release

One runner, `scripts/release-build.mjs --profile <localdev|prod>`, does the
identical build→re-sign→`build-updater-manifest.mjs` chain; only three inputs
differ (host endpoint, signing private key, baked verify pubkey). Linux
AppImages are built with updater-artifact generation disabled, so Cargo and
dependency build scripts never receive the signing key; the key is supplied
only to the final signer after patching:

- **prod** — `tauri.updater-release.conf.json` (prod endpoint + pubkey from
  base), signed by `TAURI_SIGNING_PRIVATE_KEY` (CI secret). Artifacts + manifest
  written to `--out` for CI to upload.
- **localdev** — `tauri.updater-localdev.conf.json` (localhost endpoint +
  committed throwaway pubkey + insecure transport), signed by
  `keys/localdev-updater.key`. The build moves only the endpoint's port to the
  worktree's slot (`just ports updaterLocaldev`, 8787 + slot), so worktrees can
  serve updates side by side. `node scripts/release-build.mjs e2e` runs the full local E2E
  (build OLD+NEW signed AppImages → serve → run prior app → verify swap).

The localdev↔prod trust boundary (why the localdev key is safe to commit) is in
`keys/README.md`, enforced by `updaterConfig.test.ts`.

## CI release wiring

`.gitlab-ci.yml` + `.cirrus.yml`, release pipelines (`docs/release/shipping.md`) and
prerelease tag pipelines. Each desktop build emits a
signed updater artifact + `.sig` (minisign), which `release:` assembles into one
`latest.json`. Per-OS the re-sign is always the LAST touch on the bytes:

- **Linux** — build the AppImage keyless → AppImage patch (Mesa 26 library strip +
  display-backend hook rewrite) → `cargo tauri signer sign`. The patcher repacks
  with a version-pinned, SHA-256-verified `appimagetool` and removes updater
  signing variables from both its parent and every extract/repack child process.
  It executes the same open file descriptor whose bytes passed verification,
  rather than reopening the mutable cache pathname.
- **Windows** — build the setup.exe keyless on the VM → `windows:sign` does
  Authenticode (jsign) → re-minisign via `npx @tauri-apps/cli signer sign` (so
  the signing key never reaches the Windows VM).
- **macOS** — build with `--config tauri.updater-release.conf.json` so Tauri
  notarizes then produces + minisigns the `.app.tar.gz` in one step (key passed
  to Cirrus via the `.cienv` `TAURI_` passthrough).

`release:` uploads each artifact + a `latest.json` to the package registry and
adds `latest.json` as a release asset with `filepath:/latest.json`, so the baked
`releases/permalink/latest/downloads/latest.json` endpoint resolves.

**Required CI variable:** `TAURI_SIGNING_PRIVATE_KEY` (protected; the prod key
content — the key has no password; `-p ""` / `--ci` supply the empty passphrase
the minisign format requires, so there is no password variable). `release:gate`
blocks the release unless every `.sig` + the macOS `.app.tar.gz` are present.

The manual MR form of `build:linux-appimage` cannot receive that protected
variable. It signs and verifies its rehearsal artifact with the committed
localdev fixture key instead. Production clients reject that signature by
construction; release builds (`RELEASE_TAG` set) require and verify the
production key. Release builds stamp `RELEASE_TAG`'s version, while rehearsals
without one retain the checked-in desktop version. Before either build, CI removes only the generated
`target/release/bundle/appimage` directory so a restored Cargo cache cannot add
an older-version AppImage to the new output.

## Channel = stable only

The `release:` job runs only in release pipelines on main, after `ship`, for the one
stable `vX.Y.Z` version `check:release-notes` resolved (`docs/release/shipping.md`).
Prerelease tags (`-rc`/`-nightly`/numeric `-N`) still run the build jobs (for
artifact validation), and `release:internal` DOES create a GitLab Release for
them: the internal hosted-sync build, with the package-registry files linked as
assets and no `latest.json` and no updater signatures.

GitLab resolves `permalink/latest` by the release's `released_at`, and the baked
updater endpoint is `.../releases/permalink/latest/downloads/latest.json`. An
internal release stamped with the current time would become `latest`, serve no
`latest.json`, and every production client's update check would 404 until the
next stable release (this happened for a few minutes on `v1.9.0-3`). So
`release:internal` passes `release-cli create --released-at 2000-01-01T00:00:00Z`:
a fixed far-past date keeps every internal release behind every stable one, and
`permalink/latest` only ever resolves to a stable release.
`scripts/release-channel.test.mjs` fails if that flag is dropped. The client
never downgrades (semver compare), so installs only move UP to the newest stable.

Edge: a backport stable release (older patch published after a newer minor) becomes
`permalink/latest` by date — clients above it won't downgrade, but clients below
get the backport, not the highest minor. A future **nightly channel** = a second
fixed manifest URL + a client `updateChannel` setting that selects the endpoint.

## Signature / baked-pubkey guard

`scripts/verify-updater-signature.mjs` is a pure-Node minisign verifier
(Ed25519 + BLAKE2b-512, no `minisign` binary). Both `release-build.mjs` (every
localdev/prod build, in `buildOne`) and CI's `release:` job (before assembling
`latest.json`) verify each artifact's `.sig` against the pubkey its client bakes
— localdev from the overlay, prod from base `tauri.conf.json`.

This catches the single irreversible foot-gun: a signing-key/baked-pubkey
mismatch that would brick auto-update for the entire install base (the pubkey
can't be rotated on shipped installs), plus any stale `.sig` left from before the
OS-signing step rewrote the bytes. A mismatch fails the build/release loudly
instead of shipping a permanently-unupdateable client.

## Re-sign ordering (critical)

The detached `.sig` must be the LAST touch on an artifact — after the Linux
AppImage patch and after macOS notarize / Windows Authenticode (jsign).
`release-build.mjs` re-signs after the AppImage patch; CI must re-sign after the
OS-signing step. The `release:` signature-verify step above is a second backstop:
a `.sig` made before a byte-mutating step fails verification.

## Not yet validated end-to-end

The CI release path is wired + adversarially reviewed but never run through a
real tag pipeline. The signature verification above proves key↔sig↔artifact
correctness before publish, but the actual download→swap→relaunch on a client is
still first proven only by the **second** stable release (an existing install
auto-updating to it). `scripts/release-build.mjs e2e` is
the local mirror that IS validated.

## Tested by

The unit tests in `apps/tauri/src-tauri/src/updater_commands.rs`,
`src/features/system/updater.test.ts`, `src/features/system/updateChecker.svelte.test.ts`,
`src/features/system/UpdateBanner.svelte.test.ts`, the config conformance guard
`src/lib/platform/updaterConfig.test.ts` (base HTTPS-only/no-insecure/
`createUpdaterArtifacts` off; localdev is the only place localhost/insecure/
localdev-key may appear), the stable-only channel-regex guard
`scripts/release-channel.test.mjs`, the signature verifier
`scripts/verify-updater-signature.test.mjs` (real localdev-signed fixture →
verifies; prod pubkey / tampered bytes / corrupted key → rejected), and
`scripts/{build-updater-manifest,release-build}.test.mjs`, including executable
tag/MR signing-environment checks. All run in
`pnpm run test:full`, which CI gates. The real download→verify→swap→relaunch
is a per-release manual smoke per OS (an OS-level op, not unit-testable) —
`node scripts/release-build.mjs e2e` is the closest automated rehearsal.
