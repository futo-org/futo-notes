# Android device tests

```bash
eval "$(just qa-claim android)"           # ANDROID_SERIAL + ANDROID_AVD_NAME
just test-android-ui com.futo.notes.textfirst com.futo.notes.editor
just qa-claim android --extra && just test-android-ui --shard   # whole suite over claimed emulators
```

- `test-android-ui` is the fast loop; `test-android-native-ui` is the Gradle path
  (`:app:connectedDirectDebugAndroidTest`) kept for CI parity and JUnit XML. Both run only on emulators
  this worktree claimed: instrumentation clears the dev app's data, so a physical phone is refused.
- The build is skipped when nothing changed; `--rebuild` forces it. The app stays installed, so
  `just puppet relaunch` still works afterwards.
- `--shard` extras (max three per worktree, the pool is shared) are never `$ANDROID_SERIAL` and never
  what `just puppet` drives; `just qa-release android` frees them with the first.
- AGP 9's test engine splits `class=A,B` on `,` and `=` and silently drops bare `B`, so the Gradle
  recipe sends several selectors as one `tests_regex` and checks the JUnit XML for each.
