# Worktree setup and repeatable verification

Start a task from a fetched main in its own worktree and keep one checkout for edits, builds and
verification. `just orient` reports identity and slot collisions; it claims no device and verifies no
running app.

## Setup in a plain SSH shell

`dev-env.sh` activates the pinned Node for one invocation only, so wrap **every** command from a
sparse SSH shell (`--install` adds missing Node without touching profiles or the global default):

```bash
bash scripts/dev-env.sh --install just setup portable
bash scripts/dev-env.sh just verify-run test-desktop-journeys
```

`just setup [portable|desktop|ios|android]` checks tools and prerequisites, but does not provision
SDKs, claim devices, launch apps or prove device readiness. `just setup --check` skips the install yet
may still provision Node; for a check that installs nothing use `bash scripts/dev-env.sh node
scripts/setup-worktree.mjs ios --check`. The full `just check` keeps a read-only guard: run `just
install` first when dependencies are missing.

On the Mac, run these over SSH from a dedicated worktree with the intended source, keep debug bridges
on loopback and drivers on that host, and pass `just qa-claim ios`'s `SIM` to `just verify-run
test-ios-stories`. Setup does not prove an iOS journey passed.

## Evidence

`just verify-run <recipe>` writes a gitignored `verification-runs/<time>-<id>/` (manifest, log,
report, harness artifacts) and exports `FUTO_VERIFICATION_DIR`; a harness that ignores it is not
collected, and native recipes keep only command output (collect device screenshots separately).
VOID (exit 76) means source changed during the run even if the recipe passed. Fingerprints exclude
ignored files and `keys/`, so build provenance belongs to the harness, and a generic `check` PASS
establishes no device or engine claim. Bundles may hold note bodies and debug logs: inspect before
sharing and never commit them.

`just test-desktop-journeys` (synthetic vault, `qa-target`-verified processes) covers save, lifecycle
and backlink repair on WebKitGTK/WKWebView; it does not cover physical keyboard, IME, painting or
WebView2. Offline, concurrent and deletion scenarios use `just test-cross-platform` (qa-server
ownership papercut `pc_980ab7becd04` is open).

Handoff: worktree/branch, report path, tested fingerprint and command, platform/engine and input
mechanism, failures/skips, and resources still owned. The nearest layer's full chain stays
authoritative.
