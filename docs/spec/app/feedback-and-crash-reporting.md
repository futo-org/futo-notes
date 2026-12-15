## Feedback & crash reporting

- Action feedback uses transient toasts, one at a time, auto-dismiss: a second toast replaces
  the first and restarts the clock so the newer message still gets its full read time (**5 s**
  on the web surfaces, ~3.5 s for the iOS banner, the OS's `LENGTH_SHORT`/`LENGTH_LONG` on
  Android) → shared/notifications/toastBus.svelte.ts (`TOAST_DURATION_MS`, guarded by "holds a
  message for five seconds, then clears it"), NotesStore.swift (`showTransient`), ToastSlot.kt
  (`showToast`, guarded by ToastSlotTest)
  - "Note deleted", "Moved to {folder}", "Folder created", "Path copied", etc. _(Tauri; Android
    native shows the same toasts — delete toasts "Note deleted" from both the editor ⋮ menu
    and the list long-press)_ → textfirst/TextFirstEditorScreen.kt, NoteListDialogs.kt
  - Raised from 3 s on 2026-09-02. The same slot carries the sync failure toasts, which are
    the only warning that the notes folder has gone missing, and that message names a full
    path before saying where to fix it — a capture taken 3.4 s after such a failure caught
    nothing but the ⚠ indicator (github#44 follow-up).
- Android emits delete/move success feedback only after the Rust store returns
  a committed mutation. A failed action instead reports that the note remains
  in place; it never navigates away from the editor or dismisses the move
  picker as though the mutation succeeded. → `NoteMutationOutcome`,
  `shouldCompleteNoteAction`, NoteActionCompletionTest
- An uncaught error/crash is queued; the **next launch** shows a Crash Report
  dialog: expandable "View report", an optional "What were you doing?" field,
  a **"Send crashes automatically"** checkbox, and Send / Don't Send. Enabling
  it (also available as a Settings toggle) auto-sends future reports without
  the dialog. → CrashReportDialog.svelte, crashHandler.ts _(Tauri)_
  - Expected failures in work nothing awaits (file-watcher handling, detached
    timers) are logged, not reported: a vault folder gone missing (its banner
    says so) and a failed save of the open note, which the editor retries and
    reports with its save-failed toast. → externalChangeFailure.ts _(Tauri)_
- A Rust panic queues a `rust_panic` report, including a panic UniFFI recovers
  into a thrown error. A location is reported once per process. Mobile reports
  carry the session id. → `install_rust_panic_reporter` (FFI)
  - Limit: a panic that fires and is recovered is reported next launch just
    as one that ended the process. A panic that then ends the process files
    two reports, linked by session id and never merged: the panic report plus
    the shell's own — the uncaught-exception report when the thrown error goes
    uncaught _(Android)_, the fatal-signal report when a non-throwing binding's
    `try!` traps _(iOS)_, or the native-crash exit below when Rust aborts
    _(Android)_. Android's early TLS-verifier binding runs before a vault is
    known and is not covered by the Rust hook.
- Android 11+ also reports the process deaths it recorded that no handler in
  the app can see: a native crash, a kill for not responding (ANR), and a
  low-memory or excessive-resource kill, each only when the app was foreground
  or visible at the time. Each launch stamps its process with a session id and
  app version (`setProcessStateSummary`); the next launch's background scan
  reads `getHistoricalProcessExitReasons`, turns each stamped, user-visible
  exit of the app's main process into a `native_crash` report file
  (`crash-<exit ms>-exit-<pid>.json`) carrying the dying launch's version and
  session id, the exit time, and the reason, status and importance — never the
  system's description or a trace — and records the exit identities still in
  Android's bounded history, so clock corrections do not hide later deaths. A
  repeat scan or an Activity recreation writes nothing again, and a report sent
  or discarded never comes back. Files are written whatever the setting, as an
  uncaught exception's are; the reports then pass the same scrub, dialog and
  send. → ProcessExitReports.kt, guarded by ProcessExitReportsTest _(Android)_
  - If the exit import fails, exit reports wait for a later successful import;
    JVM and Rust reports still load normally. Exit reports cannot be sent or
    discarded before import progress is durable, which would offer them again.
  - Not reported: a normal exit, force stop or swipe from Recents, an update, a
    Java crash (the uncaught-exception handler reports it), a bare
    `REASON_SIGNALED`, any background death, another process of the package,
    and deaths from before this feature (no stamp).
  - Limit: on a device where `isLowMemoryKillReportSupported()` is false, a
    low-memory kill reads as a bare SIGKILL and is not reported. Android 9 and
    10 report none of these. `device_info` is the reporting launch's. Clearing
    the app's data in Android settings forgets the progress, so stamped exits
    still in Android's history can be offered again.
- A fault that repeats within a session (same type, message, and stack) is
  reported once, not once per occurrence. An uncaught NSException does not
  also file the SIGABRT that follows it _(iOS)_. → crashHandler.ts,
  CrashReporter.swift
- The native shells run the same pipeline: an uncaught-exception handler
  (Android `Thread.setDefaultUncaughtExceptionHandler`; iOS
  `NSSetUncaughtExceptionHandler` plus fatal-signal handlers with
  pre-rendered, write-only signal paths; the stack is the crashing thread's
  frames as `<image> <offset>`, each image's UUID, and any `__crash_info`
  message such as a `try!`/`fatalError` text, symbolicated against the
  per-tag `FUTO-Notes-<version>-dSYMs.zip` release package) persists a
  desktop-schema JSON report. iOS and desktop queue reports in
  `<vault>/.crashlogs`. Android writes JVM, Rust, and process-exit reports to
  a private pending directory for the source vault under `noBackupFilesDir`.
  At launch and before a copy or switch leaves a readable vault, Android
  scrubs that vault's reports and promotes them into one private delivery queue.
  On a copy or switch, Android discards outgoing reports it could not scrub,
  including when the vault is unavailable or the delivery queue is busy. It
  also discards stale raw reports at a copy destination or before recreating a
  folder. A launch into the same vault can retry pending reports.
  Send and discard use only the stable delivery files and serialize with promotion.
  A recovery choice that changes the root after crash capture
  starts relaunches the process. Old vault-local `.crashlogs` remains ordinary
  folder content and is never a source of reports for Android.
  The next launch scans in the background. Upload recognizes the writers'
  filenames: Android uses `crash-<ms>.json` or `crash-<ms>-exit-<pid>.json`,
  Rust uses `crash-<ms>-rust-panic-<number>.json`, and iOS and desktop use a
  session prefix and a signal, exception, or error hash. Send honors the
  Settings toggles, posts to `/api/crashes` with `/api/crash` fallback, and
  deletes sent files. → CrashReporter.kt _(Android)_, CrashReporter.swift _(iOS)_
- A crash report has user data replaced with placeholders before it is offered
  for upload, so "View report" shows exactly what Send posts. Every client uses
  the shared Rust scrubber and skips reports the scrubber cannot parse.
  → `crates/futo-notes-core/src/crash_report_scrub/`,
  `LocalNoteStore::scrub_crash_report`, `local_notes_scrub_crash_report` _(Tauri)_,
  `loadPendingReports` in crashReporter.ts _(desktop)_,
  `CrashReporter.loadReports` in CrashReporter.swift _(iOS)_,
  `CrashReportQueue.promoteReports`, guarded by CrashReportQueueTest _(Android)_,
  `NoteStore.scrubCrashReport` _(native shells)_
  - A path under the vault becomes `<vault>/<folder>/…/<note>.md`; a non-note file
    keeps its extension as `<file>.<ext>`. Both separators, a case-insensitive
    Windows root, the percent-encoded (`file://`) spelling and a Tauri asset URL are recognised.
    The vault and home are also matched in their filesystem-canonical spelling, which an OS
    error can use instead of the app's (iOS `/private/var/…`, Android `/data/data/…`, a
    symlinked Documents folder), and through the links the OS keeps to the same directory in
    either direction (Android `/sdcard`, `/storage/self/primary` and `/mnt/sdcard` for
    `/storage/emulated/0`, `/data/data` for `/data/user/0`; Apple `/var` and `/tmp` for
    `/private/…`).
  - A vault or home path under another iOS app-container id
    (`…/Containers/Data/Application/<id>/…`) is the vault or home too: the container can
    move to a new id when the app updates between the crash and the next launch _(iOS)_.
  - Where a path ends is taken from the vault's own note and folder list; failing
    that, the rule takes everything up to the last `.md` (else the last extension,
    else the end of the line), because hiding too much beats leaking a title.
  - The home directory becomes `<home>`; the OS username becomes `<username>` only
    as a whole path segment, never as a word in a message.
  - The app's private data directory (`/data/user/0/<package>/…`) is left as is; it
    names only the package _(Android)_.
  - `route` `/note/<id>` becomes `/note/<note>`; `/note/new` and other routes stay.
  - In the error message and the stack only, a bare note or folder name becomes `<note>` or
    `<folder>` when it is a whole token of at least four characters that is not a
    single plain ASCII word or number (a note named `error` leaves the word
    `error` alone). The stack carries more messages than the first: an Android
    `Caused by:` line, an iOS `try!`/`fatalError` text.
  - The "What were you doing?" text is sent as the user typed it.
  - A report the scrubber skips, or cannot reach, is excluded from delivery.
    On Android, the pending file stays only until the copy, switch, or
    recreation rules above discard it or a later scrub succeeds.
    Send posts only the reports the dialog showed.
  - Limit: note content quoted inside an error message is not detectable, and
    bare-name replacement is best effort. A spelling of the vault through a link
    the user made to it (a symlink elsewhere pointing at the vault) is not
    recognised, so a path written that way keeps its folder and note names unless
    the bare-name rule catches them.
