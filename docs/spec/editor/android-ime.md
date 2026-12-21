## Android — IME

- The native editor exposes an Android input connection backed by the Rust editor session; selection and replacement ranges use the current display's UTF-16 coordinates. → apps/android/app/src/main/java/com/futo/notes/textfirst/EngineInputConnection.kt, apps/android/app/src/main/java/com/futo/notes/textfirst/EngineImeState.kt
- Composition, correction, deletion, selection and Undo preserve source ownership and the native selection, including emoji and table-cell input. → apps/android/app/src/androidTest/java/com/futo/notes/textfirst/TextFirstExitTest.kt, apps/android/app/src/androidTest/java/com/futo/notes/textfirst/TextFirstTableTest.kt
- Repeating the open composing region is a no-op; keyboard input reports only its final selection and composition to the IME, including when it flushes a held selection or commits an old mark before acting. → apps/android/app/src/main/java/com/futo/notes/textfirst/EditorEngineKeyboard.kt, apps/android/app/src/main/java/com/futo/notes/textfirst/EditorEngine.kt
- `setComposingText` places the caret at the marked end for positive `newCursorPosition` and at the marked start otherwise; finishing composition preserves that caret. → apps/android/app/src/main/java/com/futo/notes/textfirst/EditorEngineKeyboard.kt
- Backspace on an empty note is safe. Native keyboard handling does not depend on a WebView renderer or its surrounding-text implementation. → apps/android/app/src/main/java/com/futo/notes/textfirst/EngineInputConnection.kt

Selection ownership is shared with [the mobile editor](mobile.md). The shared input contract is [interpretation and input](portable-core/interpretation-and-input.md); clipboard behavior is in [mobile clipboard](mobile/clipboard.md).
