# Android — native Compose app on the emulator

Drive the app with the `puppet` skill (`FUTO_PUPPET_TARGET=android`): it claims this worktree's
emulator on first use and opens its own `adb forward`. This file covers devices, building, what
the verbs cannot reach, and the vault on disk.

## Device

`just qa-claim android` prints `ANDROID_SERIAL` and `ANDROID_AVD_NAME`; keep both, because a
serial port can be reused by another AVD after a shutdown. Direct `adb` and Gradle calls bypass
the owner guard, so run `just qa-android-target` right before them. Old-API fixtures:
`just qa-claim android --avd futo-api28` (also `futo-api29`, `futo-api30`). If host-keyboard input
turned `show_ime_with_hard_keyboard` off, re-run the claim before instrumentation QA; an image that
resets it on every boot (a fresh arm64 AVD, a headless swiftshader one) gets it set again for the
current boot only. A claim that boots its AVD blocks for a cold boot: 15–45 s here, up to 3 min on a
loaded host. The emulator runs detached, so a claim your tool timeout kills leaves it booting:
re-run the claim and it waits for that boot.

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

A direct Gradle call installs on every attached device, including emulators other worktrees
claimed, unless the shell has `$ANDROID_SERIAL` from `eval "$(just qa-claim android)"`. Run one
Android build or test recipe at a time per worktree: nothing locks `jniLibs/` or the APK outputs,
and a second recipe's staging empties them under the first (`Could not find EOCD`, or an APK
missing `libfuto_notes_ffi.so`). A dev install built on another host cannot be updated from this
one (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`: debug builds sign with each host's
`~/.android/debug.keystore`); `just android-native` checks first, and uninstalling deletes notes in
app storage, so on a device whose data matters build on the host that signed it.

`just check` treats `apps/android/` as data: it neither compiles nor tests Kotlin. Run
`just build-android-native` and `just test-android-native`; there is no Kotlin formatter recipe.
`just test-android-perf` records typing and command timings and asserts no budget.

Instrumentation: put every class in ONE `just test-android-ui` call; it clears the dev app's data
first, and runs on claimed emulators only, never a physical phone.

**A fresh AVD opens on onboarding** (storage choice, then "All files access"); on small
resolutions Continue and Grant sit below the fold.

## What the verbs cannot reach

The app's platform popups (the editor's Cut/Copy/Paste text menu, a table grip's PopupMenu) are a
`menu` section in `elements`, so `tap {"text":"Paste"}` reaches them; the text menu's selection
handles have no row, so `drag` from where a screenshot shows them. On an emulator every key, real
taps and `type` alike, arrives as committed text and `state.editor.composition` stays `-1..-1`:
composing-input behavior needs a physical phone, which agents do not drive.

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
