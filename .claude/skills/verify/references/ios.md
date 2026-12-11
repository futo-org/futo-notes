# iOS — native SwiftUI app on the simulator

Drive the app with the `puppet` skill (`FUTO_PUPPET_TARGET=ios`); its `tap`, `drag`, `type` and
`press` send real touches and keys through `axe`. This file covers the toolchain, building, what
the verbs cannot reach, and logs. `src/` does not reach the iOS app.

## Toolchain

`just ios-native` fails with a clear message when Xcode, a simulator runtime, `xcodegen`, the Rust
iOS targets or `axe` is missing. macOS has no GNU `timeout`: bound simctl or AXe calls in Node
with `execFileSync`'s or `spawnSync`'s `timeout` option.

`brew install cameroncooke/axe/axe` fails on this Mac (`Failed to parse curl version from`, a
broken Homebrew). The tarball needs no install:

```bash
mkdir -p /tmp/axe && cd /tmp/axe
curl -sL -o axe.tar.gz https://github.com/cameroncooke/AXe/releases/download/v1.8.0/AXe-macOS-v1.8.0-universal.tar.gz
tar xzf axe.tar.gz && ./axe --version    # 1.8.0
export AXE_BIN=/tmp/axe/axe              # scripts/describe-ios-ui.mjs honors this
export PATH="/tmp/axe:$PATH"             # `just puppet` runs the axe on PATH
```

## Build, install, launch

`just qa-claim ios` (pin the printed `SIM` in every block: with several booted simulators bare
`booted` is ambiguous), then `just ios-native`. `just sim-boot small` gives the 375 pt iPhone SE
for text-size and layout checks. Do not bypass `apps/ios/run.sh` with raw `xcodebuild`: unsigned
builds fail keychain reads with `errSecMissingEntitlement (-34018)`. If a build behaves strangely
after a `project.yml` or Info.plist change, `rm -rf apps/ios/.build`. A connected iPhone (Debug,
`com.futo.notes.dev`): `just ios-native-device [--device <name-or-udid>]`; `just
build-ios-native-device` makes that signed build with no device. Over SSH they sign only on a Mac with the
signing keychain set up (`apps/ios/README.md`); otherwise codesign fails `errSecInternalComponent`. Builds refuse below 20 GiB free
when the profile's simulator library is cold, 2 GiB otherwise; a positive `FUTO_IOS_MIN_FREE_GIB`
replaces that, and a `target/` cloned with `just qa-clone-target` counts as warm even when cargo
recompiles it.

Relaunch with `FUTO_PUPPET_TARGET=ios just puppet relaunch`: a bare `simctl launch` starts the app
without its puppet listener.

What the verbs cannot reach (iOS's own menus, hold-then-drag, system sheets):
[ios/native-chrome.md](ios/native-chrome.md). Seeding, saved content, preferences and sync:
[ios-data-and-sync.md](ios-data-and-sync.md).

## Preview from Linux

Use [`just ios-preview`](../../../../docs/remote-ios-testing.md#live-simulator-window) to build
on your Mac, open the simulator window locally, and get a Puppet command for that simulator.

## Recover a parked software keyboard

Keyboard keys listed off-screen with no software keyboard means the boot-attached hardware
keyboard is back. `just qa-claim ios` detaches it after each boot; a device you rebooted yourself
needs a re-claim. If keys stay off-screen, `just qa-claim ios --erase` resets the claimed
simulator: **it removes every app, vault, preference and keychain item on it**, so use it only on
state this task created (AGENTS.md, "Stop and ask first"). Then reinstall and confirm a visible key renders text
before resuming; tap success alone proves nothing.

## Screenshots and logs

`just sim-screenshot <name>`, `just sim-appearance dark|light`. If a PNG exceeds an image
reader's limit, re-encode it as JPEG (`sips -s format jpeg -s formatOptions 80 in.png --out
out.jpg`); resizing alone can leave it too large.

The app logs mostly via `print()`, which reaches only a console-attached launch:

```bash
xcrun simctl terminate "$SIM" com.futo.notes.dev 2>/dev/null
SIMCTL_CHILD_FUTO_PUPPET_PORT="${FUTO_PUPPET_PORT:-$(node scripts/lib/slot.mjs puppet)}" \
  xcrun simctl launch --console-pty "$SIM" com.futo.notes.dev   # blocks; run_in_background
xcrun simctl spawn "$SIM" log show --last 2m --debug --predicate 'process == "FutoNotesNative"'
```

`log stream` never exits and hangs a foreground shell: use `log show --last`, or background
`log stream` into a file.

## Known gotchas

- **UI queries return a 0x0 root while `just sim-screenshot` works**: a windowing problem, not the
  app. `open -a Simulator` does not fix it; `just qa-claim ios --reboot` does (M21). The same repair
  applies when `axe` queries and taps fail with `No translation object returned for simulator`
  while screenshots work (a long-booted simulator).
- **The iPad keyboard's hide key only shrinks it to the floating shortcut bar**: the boot-attached
  hardware keyboard is connected; recover as above.
- **Dictation does nothing on a simulator**: the tap reaches UIKit (`dictation tapAction` in the log)
  and the keyboard daemon logs `Dictation Enablement Prompt already being presented` with no
  prompt. It needs a physical iPhone and is no evidence about the editor.
- **Taps report success but nothing happens on every simulator**: Xcode 27's DeviceHub is running
  and holds every simulator's touchscreen (device log: `already have a main display digitizer`).
  Quit it and reboot the simulator.
- **Theme**: the editor follows a system appearance switch live. If it lags, re-open the note
  before calling it a bug.
