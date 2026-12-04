# Android — native Compose app on the emulator

Drive the app with the `puppet` skill (`FUTO_PUPPET_TARGET=android`): it claims this worktree's
emulator on first use and opens its own `adb forward`. This file covers devices, building, what
the verbs cannot reach, and the vault on disk.

## Device

`just qa-claim android` prints `ANDROID_SERIAL` and `ANDROID_AVD_NAME`; keep both, because a
serial port can be reused by another AVD after a shutdown. Direct `adb` and Gradle calls bypass
the owner guard, so run `just qa-android-target` right before them. Old-API fixtures:
`just qa-claim android --avd futo-api28` (also `futo-api29`, `futo-api30`). If host-keyboard input
turned `show_ime_with_hard_keyboard` off, re-run the claim before instrumentation QA.

## Build, install, launch

`just android-native` is the full chain; `just qa-android-apk` confirms the installed APK is this
worktree's build before you interpret anything. For app-only iteration:

```bash
cd apps/android && ./gradlew :app:installDirectDebug
adb shell am start -n com.futo.notes.dev/com.futo.notes.MainActivity
```

The APK carries only the ABI the last Rust build targeted, so after switching to a device of
another ABI rerun `just android-native`. `am start -n` is the reliable launcher: `adb shell monkey
-p … 1` exits 251 without launching on some emulators. A fresh checkout must run
`just android-native` once before a bare `gradlew` compiles (the bindings are generated).
`INSTALL_FAILED_INSUFFICIENT_STORAGE`: `adb shell pm uninstall` stale `com.futo.notes*` builds.

Instrumentation: put every class in ONE `just test-android-ui` call; it clears the dev app's data
first, and runs on claimed emulators only, never a physical phone.

**A fresh AVD opens on onboarding** (storage choice, then "All files access"); on small
resolutions Continue and Grant sit below the fold.

## What the verbs cannot reach

System UI (the share chooser, permission and settings screens) is invisible to `elements`:
`just puppet screenshot` shows it, `press {"key":"Back"}` closes it. `just android-drive state`
answers what `just puppet state` does not: which vault is live, the store's note count, whether a
migration is in flight; `just android-drive hook <name>` calls the debug build's named hooks and
waits for the app's ack (`am broadcast` alone reports success either way).

Logs: `just emu-logs`. Avoid `adb logcat -c`: it is a device-wide side effect, and hook acks are
self-identifying. IME and status-bar issues need emulator or device QA; Playwright cannot see them.

## App data

The vault depends on the onboarding storage choice; `just android-drive state` reports `vaultPath`.

- **Device storage**: `/storage/emulated/0/Documents/FUTO Notes Dev`, plain `adb shell`;
  `run-as` does NOT reach it.
- **App storage**: `/storage/emulated/0/Android/data/com.futo.notes.dev/files/futo-notes`, plain
  `adb shell` and `adb push`.
- **Legacy internal**: `files/futo-notes` under `run-as com.futo.notes.dev`. `ls -a` shows the
  storage-migration journal (`files/.storage-migration`), which outranks the stored preference.

Seed a fixture, then `FUTO_PUPPET_TARGET=android just puppet relaunch` so the scan picks it up.
`adb shell pm clear com.futo.notes.dev` does not remove a device-storage vault, which lives outside
the package. Toybox `stat` has no `--time-style`: use `stat -c '%y %n' <path>`.

`show_touches=1` draws a pointer on the emulator that `adb screenrecord` omits: overlay retained tap
coordinates as labelled annotations, and confirm each action by its result.

## Sync and camera

The emulator reaches the host as **`10.0.2.2`**, never `127.0.0.1`. For QR stories,
`eval "$(just emu-camera-poster /absolute/path/to/qr.png)"` restarts the claimed emulator with the
image as its camera poster; keep the refreshed exports. The poster is reread on a new camera
session, not when the file changes.
