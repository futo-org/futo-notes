# Verification speed

Measured causes of slow verification; the justfile is the command authority.

## test-android-native (bindings only, both flavors)

JVM unit tests read only the generated Kotlin bindings, never `libfuto_notes_ffi`, so the recipe
depends on `_android-bindings` (`ABIS=none`: host library + bindgen, no `cargo ndk`): ~130s to ~8s.
`none` still empties `jniLibs/` so a later bare `./gradlew` install cannot carry a stale `.so`.
`build-android-native`, `test-android-native-ui` and install recipes still build all three ABIs (that
~124s `release-ffi` build is what CI builds; a cheaper profile would stop checking it). Both flavors
run: the `play` pass costs ~1s warm and flavor-dependent tests (`BuildConfig.IS_PLAY_BUILD`) could
otherwise be missed.

## Cargo thrash between package selections

Cargo unifies features across `-p` selections, so `cargo test -p A -p B`, `cargo build -p ffi
--features bindgen` and the Tauri contract test resolve `serde`/`smallvec`/`serde_json` differently;
each switch dirties `futo-notes-editor` and rebuilds editor, store and ffi (5-12s). No recipe is at
fault (`cargo build -v ... | grep Dirty` names it); keep consecutive Rust commands on one selection.
The host build in `build-rust-android.sh`/`build-rust-ios.sh` passes `--features bindgen` for the same
reason. This also made the wasm script's 17-25s: the `portable_host` example re-resolves features.

## Parallel cargo and locks

`Blocking waiting for file lock on build directory` means another Cargo owns the target dir; it is not
a hang, so do not stop it. Run an independent check with
`CARGO_TARGET_DIR="$PWD/target/parallel-review"` (`just wt new` worktrees already have their own).
App QA launchers can require the ordinary `target/debug`.

## Left alone

- **vitest** (~48s on 4 workers, ~14s of it spawning isolated workers): `--pool=threads` fails 69 tests
  and `--no-isolate` trades test independence for speed. The `UNIT_TEST_MAX_WORKERS` cap
  (`scripts/lib/test-worker-budget.mjs`) is deliberate: native builds and peer worktrees starve
  uncapped pools. On a busy host lower it with `--maxWorkers=2`; do not infer a product regression
  from an overloaded host without reproducing under a bounded pool.
