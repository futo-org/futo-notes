# FUTO Notes — native mobile app

The shipping app renders the Rust Linedown engine through `NativeEditorSession`.
iOS uses TextKit 2; Android uses native text views inside Compose. Both debug and
release builds use this renderer. Notes stay Markdown; opening an unchanged note
requires no conversion or rewrite.

Mobile has no web editor host, JavaScript bridge, or
renderer-selection preference. Desktop uses the engine-backed desktop editor.

See the repo root `AGENTS.md` for builds, tests and device isolation.

## Signed device builds over SSH

macOS unlocks the login keychain only for the console session, so `just ios-native-device` or
`just deploy-ios` run over SSH fails codesign with `errSecInternalComponent`. To let SSH builds
sign, keep the Apple Development identity in a keychain of its own. `apps/ios/signing-keychain.sh`
unlocks it and points codesign at it whenever both files below exist. One-time setup on the Mac:

```bash
KC=~/Library/Keychains/futo-dev-signing.keychain-db
PASSF=~/.config/futo-notes/dev-signing-keychain.pass
mkdir -p -m 700 ~/.config/futo-notes && (umask 077; openssl rand -hex 24 > "$PASSF")
security create-keychain -p "$(cat "$PASSF")" "$KC" && security set-keychain-settings "$KC"
security list-keychains -d user | xargs security list-keychains -d user -s "$KC"   # -s replaces the list
# In Terminal on the Mac itself: export the team's identity from Keychain Access as a .p12, then
security import id.p12 -k "$KC" -T /usr/bin/codesign   # asks for the .p12 password
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$(cat "$PASSF")" "$KC"
rm id.p12
```

Anyone who can read the password file can sign development builds as that identity; those
install only on the team's registered devices, and the certificate can be revoked. Builds sign
only from this keychain while it exists: when Xcode renews the certificate (it lands in the login
keychain), import the new identity here too.
