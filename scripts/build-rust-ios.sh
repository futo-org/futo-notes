#!/usr/bin/env bash
# Build futo-notes-ffi for iOS (device + simulator), generate the UniFFI Swift
# bindings, and assemble FutoNotesFfi.xcframework that the SwiftUI app links.
#
# Built with the `release-ffi` profile (Cargo.toml) by default: the workspace
# release profile uses panic="abort", which breaks UniFFI's panic catching.
# FUTO_IOS_FFI_PROFILE=dev skips LTO so this script reruns in ~10s instead of
# ~50s after a crate edit; apps/ios/run.sh, run-device.sh and the test-ios-native
# and test-ios-native-ui recipes set it.
set -euo pipefail

PROFILE="${FUTO_IOS_FFI_PROFILE:-release-ffi}"
case "$PROFILE" in dev) OUT_DIR=debug ;; *) OUT_DIR="$PROFILE" ;; esac

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# The iOS build is macOS-only (xcrun, lipo, xcodebuild). On Linux it used to
# compile Rust for minutes and only then die inside cc-rs on the missing
# xcrun (pc_d48cfd0861aa) — refuse up front instead.
if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "ERROR: iOS builds require macOS (xcrun/lipo/xcodebuild); this host is $(uname -s)." >&2
  exit 1
fi

# A toolchain bump (rust-toolchain.toml) installs no iOS std, so each cargo
# build below would die with E0463 one target at a time. Name every missing
# target in one command before compiling anything.
if command -v rustup >/dev/null; then
  NEEDED_TARGETS=(aarch64-apple-ios-sim)
  [[ -n "${FUTO_IOS_SIM_ARM64_ONLY:-}" ]] || NEEDED_TARGETS+=(aarch64-apple-ios x86_64-apple-ios)
  INSTALLED_TARGETS="$(rustup target list --installed)"
  MISSING_TARGETS=()
  for target in "${NEEDED_TARGETS[@]}"; do
    grep -qx "$target" <<<"$INSTALLED_TARGETS" || MISSING_TARGETS+=("$target")
  done
  if (( ${#MISSING_TARGETS[@]} )); then
    echo "ERROR: Rust std is not installed for: ${MISSING_TARGETS[*]}" >&2
    echo "  rustup target add ${MISSING_TARGETS[*]}" >&2
    exit 1
  fi
fi

# cargo relocates its target dir under CARGO_TARGET_DIR (e.g. one warm target/
# shared across worktrees); the hardcoded target/… paths below would then miss
# the freshly built artifacts (pc_2439ab43fc9b, Android sibling).
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
# Fail before expensive compilation when the target volume is already full; a
# profile with no simulator library yet is a cold build and needs far more.
node scripts/ios-build-space.mjs "$TARGET_DIR" "$OUT_DIR"

# Xcode's python3 shim exports CPATH=/usr/local/include and LIBRARY_PATH=/usr/local/lib
# to its children, and the test recipes run under it (scripts/ios-test-session.py). ring
# and zstd-sys track CPATH, so alternating them with `just ios-native` rebuilt the Rust
# dependency chain for every slice (pc_7b71494ae920). Host paths do not belong in an iOS
# build: drop exactly those values.
[[ "${CPATH:-}" != /usr/local/include ]] || unset CPATH
[[ "${LIBRARY_PATH:-}" != /usr/local/lib ]] || unset LIBRARY_PATH

# Rust's aarch64-apple-ios target defaults to a 10.0 minimum, but C objects
# built by cc-rs deps (zstd-sys via tantivy in futo-notes-search) reference
# ___chkstk_darwin, which the 10.0 libSystem stubs lack. Pin the deployment
# target to match the app's floor so device links succeed.
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-14.0}"

# FUTO_LICENSE_ENV=staging|production overrides which FUTOpay org the license
# crate verifies and buys against (default: the bundle id's `.dev` split).
# It is compiled in, so it must be set on THIS build; say so loudly.
if [[ -n "${FUTO_LICENSE_ENV:-}" ]]; then
  echo "==> FUTO_LICENSE_ENV=$FUTO_LICENSE_ENV — license org forced for this build (overrides the bundle id)"
fi

APP="apps/ios"
GEN="$APP/Sources/Generated"
XCF="$APP/FutoNotesFfi.xcframework"
HEADERS="$TARGET_DIR/uniffi-headers"

# A host/default SDK can resolve Security.framework from the macOS SDK while
# linking an iOS library. Select the SDK per invocation, including the host
# library and binding generator, rather than inheriting one SDK for all targets.
IOS_DEVICE_SDK="$(xcrun --sdk iphoneos --show-sdk-path)"
IOS_SIMULATOR_SDK="$(xcrun --sdk iphonesimulator --show-sdk-path)"
IOS_HOST_SDK="$(xcrun --sdk macosx --show-sdk-path)"

SIM_ARM64_ONLY="${FUTO_IOS_SIM_ARM64_ONLY:-}"

if [[ -z "$SIM_ARM64_ONLY" ]]; then
  echo "==> Building futo-notes-ffi for device (aarch64-apple-ios)"
  SDKROOT="$IOS_DEVICE_SDK" cargo build -p futo-notes-ffi --target aarch64-apple-ios --profile "$PROFILE"
fi

echo "==> Building futo-notes-ffi for simulator (aarch64-apple-ios-sim)"
SDKROOT="$IOS_SIMULATOR_SDK" cargo build -p futo-notes-ffi --target aarch64-apple-ios-sim --profile "$PROFILE"

if [[ -z "$SIM_ARM64_ONLY" ]]; then
  echo "==> Building futo-notes-ffi for simulator (x86_64-apple-ios)"
  SDKROOT="$IOS_SIMULATOR_SDK" cargo build -p futo-notes-ffi --target x86_64-apple-ios --profile "$PROFILE"
fi

echo "==> Building host lib (for binding generation metadata)"
# Same features as the bindgen run below: a plain build resolves `serde` with
# other features, so each of the two commands dirtied the other and every call
# recompiled editor, store and ffi twice.
SDKROOT="$IOS_HOST_SDK" cargo build -p futo-notes-ffi --features bindgen

# UniFFI's optional formatter is the unrelated `swiftformat` executable, not
# Xcode's `swift-format`. These generated files are excluded from Swift lint;
# skip that optional pass instead of warning on every otherwise healthy build.
echo "==> Generating Swift bindings"
rm -rf "$GEN"; mkdir -p "$GEN"
SDKROOT="$IOS_HOST_SDK" cargo run -p futo-notes-ffi --features bindgen --bin uniffi-bindgen -- generate \
  --library "$TARGET_DIR/debug/libfuto_notes_ffi.dylib" \
  --language swift --no-format \
  --out-dir "$GEN"

echo "==> Assembling module headers"
rm -rf "$HEADERS"; mkdir -p "$HEADERS"
cp "$GEN/futo_notes_ffiFFI.h" "$HEADERS/"
cp "$GEN/futo_notes_ffiFFI.modulemap" "$HEADERS/module.modulemap"
rm -f "$GEN/futo_notes_ffiFFI.h" "$GEN/futo_notes_ffiFFI.modulemap"

echo "==> Creating $XCF"
rm -rf "$XCF"
if [[ -n "$SIM_ARM64_ONLY" ]]; then
  echo "==> FUTO_IOS_SIM_ARM64_ONLY=$SIM_ARM64_ONLY — xcframework holds the arm64 simulator slice only"
  xcodebuild -create-xcframework \
    -library "$TARGET_DIR/aarch64-apple-ios-sim/$OUT_DIR/libfuto_notes_ffi.a" -headers "$HEADERS" \
    -output "$XCF"
else
  SIM_UNIVERSAL="$TARGET_DIR/universal-apple-ios-sim"
  rm -rf "$SIM_UNIVERSAL"
  mkdir -p "$SIM_UNIVERSAL"
  lipo -create \
    "$TARGET_DIR/aarch64-apple-ios-sim/$OUT_DIR/libfuto_notes_ffi.a" \
    "$TARGET_DIR/x86_64-apple-ios/$OUT_DIR/libfuto_notes_ffi.a" \
    -output "$SIM_UNIVERSAL/libfuto_notes_ffi.a"
  xcodebuild -create-xcframework \
    -library "$TARGET_DIR/aarch64-apple-ios/$OUT_DIR/libfuto_notes_ffi.a" -headers "$HEADERS" \
    -library "$SIM_UNIVERSAL/libfuto_notes_ffi.a" -headers "$HEADERS" \
    -output "$XCF"
fi

echo "==> Done: $XCF and $GEN/futo_notes_ffi.swift"
