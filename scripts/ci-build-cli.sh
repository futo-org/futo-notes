#!/usr/bin/env bash
# Build one release binary of the futo-notes CLI (apps/cli) and prove it before
# it can reach a GitLab Release.
#
#   scripts/ci-build-cli.sh <rust-target> <os> <arch>
#   scripts/ci-build-cli.sh x86_64-unknown-linux-musl linux x86_64
#
# Writes cli-dist/futo-notes-cli-<version>-<os>-<arch> under the repo root,
# where <version> is RELEASE_TAG without its `v` (the version check:release-notes
# resolved), or 0.0.0-dev on a pipeline that builds no release. The `release`
# job uploads only files named with its own version, so a dev-named binary can
# never be published. The version is stamped into `futo-notes --version`.
#
# Every check fails the build (M11): the file must exist, `file` must name the
# expected format and CPU, a Linux binary must be static (a dynamic one would
# download fine and then fail on any other distro), and a binary this machine
# can run must print the stamped version and create, then read, a note in a
# scratch vault. CLI_SMOKE_RUNNER runs a foreign-CPU binary through an
# emulator (qemu-aarch64 for the arm64 Linux build); a foreign macOS binary
# (x86_64 on an Apple Silicon VM without Rosetta) gets the `file` check only.
#
# Runs in the CI images and Tart VMs, which have no `just` (scripts/AGENTS.md).
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "usage: $0 <rust-target> <os> <arch>" >&2
  exit 2
fi
TARGET="$1"
OS="$2"
ARCH="$3"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

case "$OS/$ARCH" in
  linux/x86_64) EXPECT_FORMAT="ELF 64-bit"; EXPECT_CPU="x86-64" ;;
  linux/arm64) EXPECT_FORMAT="ELF 64-bit"; EXPECT_CPU="ARM aarch64" ;;
  macos/x86_64) EXPECT_FORMAT="Mach-O 64-bit executable"; EXPECT_CPU="x86_64" ;;
  macos/arm64) EXPECT_FORMAT="Mach-O 64-bit executable"; EXPECT_CPU="arm64" ;;
  *) echo "unknown os/arch: $OS/$ARCH" >&2; exit 2 ;;
esac

VERSION="${RELEASE_TAG:-}"
VERSION="${VERSION#v}"
if [ -z "$VERSION" ]; then
  VERSION="0.0.0-dev"
fi
echo "Building futo-notes CLI $VERSION for $TARGET"

cd "$ROOT"
# rust-toolchain.toml picks the toolchain; the target is added to that one.
rustup target add "$TARGET"
FUTO_NOTES_CLI_VERSION="$VERSION" \
  cargo build --release --locked -p futo-notes-cli --target "$TARGET"

BIN="$ROOT/target/$TARGET/release/futo-notes"
test -f "$BIN" || { echo "no binary at $BIN" >&2; exit 1; }

DESCRIPTION="$(file -b "$BIN")"
echo "file: $DESCRIPTION"
case "$DESCRIPTION" in
  *"$EXPECT_FORMAT"*"$EXPECT_CPU"*) ;;
  *) echo "expected a $EXPECT_FORMAT $EXPECT_CPU binary" >&2; exit 1 ;;
esac
if [ "$OS" = linux ]; then
  case "$DESCRIPTION" in
    *"statically linked"* | *"static-pie linked"*) ;;
    *) echo "the Linux binary is not static" >&2; exit 1 ;;
  esac
fi

RUN=()
if [ -n "${CLI_SMOKE_RUNNER:-}" ]; then
  RUN=("$CLI_SMOKE_RUNNER")
fi
if [ "$OS/$ARCH" = macos/x86_64 ] && [ "$(uname -m)" != x86_64 ] &&
  ! arch -x86_64 /usr/bin/true 2>/dev/null; then
  echo "No Rosetta here: the macOS x86_64 binary gets the file check only"
else
  if [ "$OS/$ARCH" = macos/x86_64 ] && [ "$(uname -m)" != x86_64 ]; then
    RUN=(arch -x86_64)
  fi
  SMOKE="$(mktemp -d)"
  # A scratch HOME and XDG directories, so the smoke run never reads or writes
  # this machine's real CLI configuration. The odd RUN expansion keeps an empty
  # array legal under `set -u` in macOS's bash 3.2.
  cli() {
    HOME="$SMOKE" XDG_CONFIG_HOME="$SMOKE/c" XDG_STATE_HOME="$SMOKE/s" XDG_CACHE_HOME="$SMOKE/k" \
      ${RUN[@]+"${RUN[@]}"} "$BIN" "$@"
  }
  REPORTED="$(cli --version)"
  echo "--version: $REPORTED"
  case "$REPORTED" in
    *"$VERSION"*) ;;
    *) echo "--version does not report $VERSION" >&2; exit 1 ;;
  esac
  cli init "$SMOKE/vault" >/dev/null
  cli create smoke --body ok >/dev/null
  READ="$(cli read smoke)"
  test "$READ" = ok || { echo "smoke read returned '$READ', not 'ok'" >&2; exit 1; }
  test -f "$SMOKE/vault/smoke.md" || { echo "smoke note is not in the scratch vault" >&2; exit 1; }
  rm -rf "$SMOKE"
  echo "Smoke run passed"
fi

OUT="$ROOT/cli-dist/futo-notes-cli-$VERSION-$OS-$ARCH"
mkdir -p "$ROOT/cli-dist"
cp "$BIN" "$OUT"
chmod 0755 "$OUT"
test -s "$OUT" || { echo "copy to $OUT failed" >&2; exit 1; }
if command -v sha256sum >/dev/null; then
  sha256sum "$OUT"
else
  shasum -a 256 "$OUT"
fi
