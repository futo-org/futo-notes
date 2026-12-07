# CLI — Releases

Part of [cli.md](../cli.md).

- Every release carries four CLI binaries: Linux x86_64 and arm64, both static (musl) so they run on any distribution, and macOS arm64 and x86_64. → `ci/cli.yml`
- The macOS binaries are not signed with a Developer ID and not notarized; one downloaded by a browser stays quarantined until the user clears it.
- `futo-notes --version` reports the release version, stamped at build time; a local build reports the crate version.
- Each build job fails unless the binary exists, `file` names the expected format and CPU, a Linux binary is static, and, where the build machine can run it, it reports the version and creates and reads a note in a scratch vault. The macOS x86_64 binary gets the format check only when the build VM has no Rosetta. → `scripts/ci-build-cli.sh`
- The Linux arm64 binary is cross-built and its smoke run goes through `qemu-aarch64`.
- The three build jobs (`build:cli:linux-x86_64`, `build:cli:linux-arm64`, `build:cli:macos`) are in `release:gate.needs`, and the gate fails when any binary is missing, so a broken CLI build blocks the whole release.
- `release` uploads them as `futo-notes-cli-<version>-<os>-<arch>` with `futo-notes-cli-<version>-SHA256SUMS` and links all five on the GitLab Release. → `ci/release.yml`
- Each link has a stable path, so `/-/releases/permalink/latest/downloads/futo-notes-cli-<os>-<arch>` and `…/futo-notes-cli-SHA256SUMS` always fetch the latest release's files.
- The checksum file lists each binary under both its versioned and its stable name, so `sha256sum -c` checks whichever name it was saved under.
- Prerelease tag pipelines build the binaries but the internal release does not carry them.
- On other main pipelines the build jobs run when the CLI or its build changes and by hand otherwise; their binaries are named `0.0.0-dev`, which `release` can never upload.
- `apps/cli/README.md` is the install page: download, checksum, `PATH`, `init`, `auth pair`, sync, and where settings and credentials live. The invite prompt links it (`CLI_INFO_URL`, the raw file on `main`). → `crates/futo-notes-sync/src/pairing/mod.rs`
