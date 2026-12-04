# Debug-only automation hooks

`app/src/debug/java/com/futo/notes/testhook/` is a broadcast-driven command surface (the counterpart of
desktop `window.__testSync`); an accessibility dump costs ~2s and shows what Compose rendered, not what
the app holds (M21). Add one in `MainActivity.testHooks()` (`MainActivityTestHooks.kt`).

- **A hook calls an entry point the UI already calls**, with no behavior of its own, or the test stops
  testing the app.
- **Throw on a bad argument**: a silent no-op looks like a hung flow.
- **Never widen `main` to serve a hook**; read state in `MainActivity`.
- **Debug source set only.** Release compiles a no-op sibling; do not turn that into a
  `BuildConfig.DEBUG` branch in `main`, which ships a shell-reachable way to move the user's notes.
- The `state` hook's fields are mirrored in `tests/lib/android/testHooks.mjs` (`STATE_FIELDS`) with no
  compile-time link; change both sides.
