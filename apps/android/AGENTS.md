# apps/android — native Compose shell

Read the root `AGENTS.md` first. A Jetpack Compose shell over the shared Rust core (`futo-notes-ffi`,
UniFFI Kotlin bindings) with the native Linedown editor; the Rust editor session owns document bytes,
revisions, saving and merging. `just --list` has the recipes (`just android-native`,
`just test-android-native`, `just test-android-ui`, `just android-drive`).

## Building

- **Changed an Android dependency? Run `just android-lock` and commit `app/gradle.lockfile`.** The
  release classpaths are locked for FUTO's Trivy scan; a release build fails on a library missing
  from it.
- A fresh worktree is not warm: `SDK location not found` means no `local.properties` (export
  `ANDROID_HOME` or run `just android-native` once); a Kotlin error on a missing UniFFI symbol means
  the gitignored bindings do not exist yet (`just build-rust-android`).
- After changing `futo-notes-ffi` or a crate it re-exports, rebuild bindings first (M9). The FFI build
  uses `release-ffi` (plain release's `panic = "abort"` breaks UniFFI's `catch_unwind`).
- **Do not export `JAVA_HOME`** to fix a gradle failure: `gradle/gradle-daemon-jvm.properties` pins
  the daemon to JDK 21; `scripts/gradle-jdk-pin.test.mjs` fails if an entry point re-adds it.
- Dev recipes build the FFI only for the connected device's ABI, and each build starts `jniLibs/`
  empty, so an install carries only that ABI and crashes at library load elsewhere. Leave `ABIS`
  unset for a release; a release build refuses to start until every shipped ABI is staged.
- `just deploy-android` needs `apps/android/keystore.properties` in the checkout; copy the gitignored
  file from the primary checkout into a worktree. Keep credentials out of logs and git.

## Distribution flavors — `direct` and `play`

Every variant is `<flavor><BuildType>`; there is no plain `assembleDebug`. `direct` (APK: GitLab,
Obtainium, F-Droid) is the default for iteration; `play` is the AAB for Google Play only
(`FUTO_ANDROID_FLAVOR=play`, or `just deploy-android play`).

- **They are the same app.** Same `applicationId` (`com.futo.notes`, `.dev` on debug), same signing,
  no `applicationIdSuffix`, so a user keeps their notes across channels. `DistributionFlavorTest` fails
  if you break this.
- `BuildConfig.IS_PLAY_BUILD` is the seam, only for behavior Google Play's policy requires. The
  flavor reports where it ships from; it never decides what that means. Prefer, in order: a
  per-flavor `buildConfigField` (`LICENSE_DISTRIBUTION` is the example), `if (IS_PLAY_BUILD)` in
  `main`, then a flavor source set. `play` buys the hosted subscription through Play Billing;
  `direct` has a no-store sibling at the same name (`DirectHasNoPlayBillingTest`, ADR 0007).
- Both flavors must compile and pass unit tests (`just test-android-native` runs both).
- Renaming a flavor moves output paths (`apk/<flavor>/<buildType>/` but `bundle/<flavor><BuildType>/`)
  and a missed consumer silently finds nothing (M17). `scripts/premerge-test-parity-mobile.test.mjs`
  lists every consumer.

## Source sets

`app/src/debug` holds debug-only surfaces (`testhook/`, `puppet/`); `app/src/release` holds no-op
stand-ins at the same FQN. A flavor source set needs the same no-op-sibling discipline.
`uniffi/` and `jniLibs/` are generated and gitignored; `ToolbarSpec.kt`/`TitleSpec.kt` are generated
from `packages/editor/src/toolbar.ts` and `filename.ts` (`just toolbar-spec` / `just title-spec`).

## Constraints

- **CRITICAL — dev/prod data split (M3).** Debug builds use the `.dev` application id, which isolates
  APP/INTERNAL storage; DEVICE mode uses `FUTO Notes Dev`. The gate is the `.dev` applicationId
  (`NotesStorage.isDevBuild`), never `BuildConfig.DEBUG`: the `-PfutoEditorPerf=true` variant is
  non-debuggable yet still a dev install. `NotesStorage.kt` holds one of three copies of the notes-root
  split (registry entry `notes-root-triplet`): touch one, touch all, in one commit.
- I/O belongs on `Dispatchers.IO`; `hasBootstrapped` separates loading from empty (M1).
- `app/src/main/java/org/rustls/platformverifier/CertificateVerifier.kt` is **vendored** from upstream v0.7.1 (the
  `rustls-platform-verifier` version `Cargo.lock` pins) with two local changes: it rebuilds the trust
  manager when the user CA directories change, and checks revocation only against a stapled OCSP
  response (a definite REVOKED rejects), never fetching. When the pin moves, re-copy and re-apply
  them (`git log -p` shows them). `BuildConfig.kt` (`TEST = false`) beside it is ours. A binding
  failure (`PlatformTrust.isBound`) must leave the app usable offline and only refuse to sync. Never
  fix stale Android trust by rebuilding the Rust verifier; the core re-checks remembered chains
  through this one.

## Testing

- Push logic down: a pure function with a JVM test in `app/src/test/` (pattern: `StorageSwitchPlan.kt`;
  `SyncManagerDefaultsTest.kt` reads the full `validateServerUrl` fixture, a lock not a sample), or
  better a Rust crate (root section 4). Instrumentation is for what only a device shows: the
  storage-switch success path ends in `Runtime.exit(0)`, which a runner reports as a crash.
- CI runs instrumented tests (`test:android:instrumentation`); local `just check` has no emulator.
- Pass every class to ONE `just test-android-ui` call: it builds once and runs all selectors in
  one `am instrument`. Claimed emulators only; it clears the app's data. Details:
  `docs/agents/android-device-tests.md`.
- Changing a broadcast test hook (`app/src/debug/.../testhook/`) or the `state` hook: read
  `docs/agents/android-test-hooks.md` first.

## Traps

- Dialogs and menus render in separate windows, so a node can be absent from an early dump.
- `run-as … ls files` hides dotfiles, including the storage-migration journal
  (`files/.storage-migration`), which outranks the stored preference at startup: a storage switch
  that reverts itself is usually a stale journal (`ls -a`).
- `am broadcast` succeeds whether or not anything received it; hooks wait for the app's own ack.

## Driving under QA

Respect `$ANDROID_SERIAL` (from `just qa-claim android`); never touch an unclaimed device. Use
`FUTO_PUPPET_TARGET=android just puppet` before an accessibility dump; the emulator reaches local
services at `10.0.2.2`. Playbook: `/verify` skill's `references/android.md`.
