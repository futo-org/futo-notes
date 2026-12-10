# iOS app data and sync verification

## App data

The debug vault is plain files, usable both ways (fixtures in, verification out):

```bash
NOTES="$(xcrun simctl get_app_container "$SIM" com.futo.notes.dev data)/Documents/fake-notes"
printf '# Seeded\n\n- [ ] task\n' > "$NOTES/Seeded Note.md"
FUTO_PUPPET_TARGET=ios just puppet relaunch   # the scan runs at launch
```

**An empty vault auto-seeds `Welcome.md`**, so wipe-and-relaunch never shows "No notes yet". To
reach true-empty, delete the last note in-app and do not relaunch.

**Preferences:** change them in the app when possible. Otherwise terminate the app **before**
`xcrun simctl spawn "$SIM" defaults write …`, then relaunch: a running app keeps its cached value
while `defaults read` shows yours. Editing the plist directly is unreliable even after
termination (`cfprefsd` caches it). In plutil keypaths literal dots need escaping
(`futo\.serverURL`); `defaults` takes the literal key.

**Physical devices:** never `devicectl device copy to … --remove-existing-content true`: it can
remove the app's whole Documents tree, even when the destination names one subdirectory and the
command exits nonzero.

**Exact text:** under `just puppet type`, autocapitalize and predictive text rewrite note fields
(`para-1-ios` → `Para-1-iOS`), typing into a prefilled field appends, and on iOS 27 HID keys can
deliver nothing while reporting success. Use the verbs (`do Insert`, `do Replace`, `SetTitle`,
`SetSearchQuery`) or digit/hyphen markers, and verify on disk byte for byte.

**Keyboard toolbar:** every item is a verb (`Bold`, `Heading1`, `TaskList`, …; `actions` lists them
while the editor is focused). On a 402 pt iPhone only the first eight items sit inside the bar,
and a tap past its right edge does nothing: use the verb, or `just puppet drag` right to left
along the bar's row (its `y` from `elements`) to scroll it. An item off screen is not broken.

## Sync

The simulator shares the Mac's network: `http://127.0.0.1:<port>` reaches a host server (a
physical iPhone needs the Mac's LAN IP). When the package registry is unreachable and
`~/.cache/futo-notes` is cold, record sync happy-path stories as **Blocked**, not failed.

A simulator keychain `reset` does **not** reliably remove a root added with
`keychain add-root-cert`. For a negative TLS-trust test, present a certificate from a second CA
that was never installed.
