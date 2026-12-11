#!/usr/bin/env bash
# Build & run the FUTO Notes native iOS app on a CONNECTED PHYSICAL iPhone.
#
# Same app as run.sh (simulator), but a physical device requires code signing.
# Uses FUTO_DEV_TEAM or apps/ios/.signing-team for the Apple Developer team
# (scripts/ios-signing-team.mjs; a worktree falls back to the primary checkout's).
#
# Usage:
#   apps/ios/run-device.sh              # auto-detect device + team
#   apps/ios/run-device.sh --device "Justin’s iPad"   # pick a device by name/UDID
#   FUTO_IOS_DEVICE="aha" apps/ios/run-device.sh     # the same, from the environment
#   apps/ios/run-device.sh --build-only # signed device build only: no device, install or launch
#   FUTO_DEV_TEAM=XXXXXXXXXX apps/ios/run-device.sh
#   echo XXXXXXXXXX > apps/ios/.signing-team
set -euo pipefail

BUILD_ONLY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --build-only) BUILD_ONLY=1 ;;
    --device)
      if [ $# -lt 2 ] || [ -z "$2" ]; then
        echo "--device needs a device name, UDID or CoreDevice identifier" >&2
        exit 2
      fi
      export FUTO_IOS_DEVICE="$2"
      shift
      ;;
    *) echo "unknown option $1 (use --build-only or --device <name-or-udid>)" >&2; exit 2 ;;
  esac
  shift
done
if [ "$BUILD_ONLY" = 1 ] && [ -n "${FUTO_IOS_DEVICE:-}" ]; then
  echo "--build-only installs on no device; drop --device / FUTO_IOS_DEVICE" >&2
  exit 2
fi

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

APP_DIR="apps/ios"
DERIVED="$APP_DIR/.build-device"
# Debug builds use the dev bundle id (com.futo.notes.dev) + a separate
# data root + dev keychain so a dev install can never overwrite the production
# app or its notes/creds. The actual id is read back from the built bundle
# below (see project.yml dev config); this is only the fallback.
BUNDLE_ID="com.futo.notes.dev"

# ── Detect the connected physical device (shared with `just deploy-ios`) ──
# A build-only run targets the generic iOS destination, so it needs no device.
if [ "$BUILD_ONLY" = 0 ]; then
  UDID=$(node scripts/ios-device-id.mjs)
fi

# ── Signing team ──
# FUTO_DEV_TEAM, else apps/ios/.signing-team here or in the primary checkout.
TEAM=$(node scripts/ios-signing-team.mjs)
echo "==> Signing team: $TEAM"
source "$ROOT/apps/ios/signing-keychain.sh"

echo "==> Building Rust note + sync core (UniFFI) -> FutoNotesFfi.xcframework"
FUTO_IOS_FFI_PROFILE="${FUTO_IOS_FFI_PROFILE:-dev}" bash "$ROOT/scripts/build-rust-ios.sh"

echo "==> Generating Xcode project (xcodegen)"
( cd "$APP_DIR" && xcodegen generate )

echo "==> Building signed app for device"
# Full output goes to a log file: quiet (last 3 lines) on success, the whole
# thing on failure — `build | tail -3` used to throw away the actual error
# (e.g. a codesign failure) and leave only "** BUILD FAILED **" + a file path.
BUILD_LOG="$(mktemp)"
trap 'rm -f "$BUILD_LOG"' EXIT
if xcodebuild -project "$APP_DIR/FutoNotesNative.xcodeproj" \
  -scheme FutoNotesNative -configuration Debug \
  -destination 'generic/platform=iOS' \
  -derivedDataPath "$DERIVED" \
  DEVELOPMENT_TEAM="$TEAM" \
  CODE_SIGN_STYLE=Automatic \
  CODE_SIGNING_ALLOWED=YES \
  CODE_SIGNING_REQUIRED=YES \
  CODE_SIGN_IDENTITY="Apple Development" \
  ${SIGNING_ARGS[@]+"${SIGNING_ARGS[@]}"} \
  -allowProvisioningUpdates \
  build > "$BUILD_LOG" 2>&1; then
  tail -3 "$BUILD_LOG"
else
  echo "==> xcodebuild failed:" >&2
  cat "$BUILD_LOG" >&2
  exit 1
fi

APP=$(find "$DERIVED/Build/Products/Debug-iphoneos" -maxdepth 1 -name "*.app" | head -1)
if [ -z "$APP" ]; then echo "Build produced no .app" >&2; exit 1; fi
if [ "$BUILD_ONLY" = 1 ]; then
  echo "==> Built $APP (--build-only: not installed)"
  exit 0
fi

# Read the real bundle id from the built app so install/launch always match the
# active config (dev for Debug, prod for a future Release build).
BUNDLE_ID=$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$APP/Info.plist" 2>/dev/null \
  || echo "$BUNDLE_ID")

echo "==> Installing $APP"
xcrun devicectl device install app --device "$UDID" "$APP"
echo "==> Launching $BUNDLE_ID"
xcrun devicectl device process launch --device "$UDID" "$BUNDLE_ID"
echo "==> Done. FUTO Notes is running on your iPhone."
