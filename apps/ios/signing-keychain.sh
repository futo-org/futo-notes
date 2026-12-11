# Sourced by run-device.sh and deploy.sh before their signed xcodebuild.
#
# macOS unlocks the login keychain only for the console session, so a build over
# SSH fails codesign with errSecInternalComponent. A Mac set up for remote builds
# (apps/ios/README.md, "Signed device builds over SSH") keeps the Apple
# Development identity in its own keychain, with that keychain's password in a
# 600 file. When both exist, unlock it and point codesign at it; otherwise
# signing uses the login keychain as before.
SIGNING_KEYCHAIN="$HOME/Library/Keychains/futo-dev-signing.keychain-db"
SIGNING_KEYCHAIN_PASS_FILE="$HOME/.config/futo-notes/dev-signing-keychain.pass"
SIGNING_ARGS=()
if [ -f "$SIGNING_KEYCHAIN" ] && [ -f "$SIGNING_KEYCHAIN_PASS_FILE" ]; then
  security unlock-keychain -p "$(cat "$SIGNING_KEYCHAIN_PASS_FILE")" "$SIGNING_KEYCHAIN"
  # Without --keychain, codesign finds the same identity in the locked login
  # keychain first and still fails.
  SIGNING_ARGS=("OTHER_CODE_SIGN_FLAGS=--keychain \"$SIGNING_KEYCHAIN\"")
  echo "==> Signing keychain: $SIGNING_KEYCHAIN"
fi
