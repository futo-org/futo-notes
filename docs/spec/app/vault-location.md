## Vault location & file-manager access

- The vault should be reachable from the OS file browser so users can open, back
  up, and inter-operate with their notes ("file over app"). The Rust core does
  direct `std::fs` path I/O, so SAF / content-URIs are not viable — a
  user-visible vault must be a real filesystem path.
- **Desktop:** the vault is a normal folder (`~/Documents/futo-notes`), always
  browsable; changeable in Settings. Rust resolves the active/default folder
  only through `vault_location.rs`; debug builds retain the separate
  `~/Documents/fake-notes` root. → [desktop-rust.md](../desktop-rust.md) "Vault
  and desktop safety boundaries"
- **iOS:** the vault lives in the app's Documents container
  (`Documents/futo-notes`) and is exposed in the Files app under
  "On My iPhone → FUTO Notes" via `UIFileSharingEnabled` +
  `LSSupportsOpeningDocumentsInPlace`. Sync state / crash logs are dotfiles
  inside the vault, which the Files app hides. Applies to all installs (it only
  reveals the existing folder — no migration). Deleted from the Files app while
  the app runs, it is found by the next thing the app does with it (a save, an
  open, a return to the app) and a screen covers the app without closing it, so
  the open editor keeps its unsaved edit: **Try again** rereads the folder once
  it is restored from Recently Deleted and saves the edit, and **Start with an
  empty folder** makes it again, empty, and saves the edit there. A launch makes
  a gone folder again silently, since it cannot tell it from a first run.
  → `NotesStore.rootMissing`, `MissingNotesFolderView` _(iOS)_
- **Android:** storage is chosen on first run (Obsidian-style picker) and is
  switchable later in Settings → Storage. A launch with Device storage saved but
  no All-files access (a revoked grant, or a reinstall, which restores the saved
  mode from Android's backup but never the grant) names the folder and asks for
  the grant again, or offers App storage instead; a grant turned on in Android's
  Settings opens the notes on return to the app. On Android 11+ the picker offers two
  modes and Device storage is the pre-selected recommended default; on API < 30
  it offers only App storage because Device storage depends on All-files access:
  - **Device storage** — a folder on shared storage that the user chooses with
    the in-app folder picker (internal storage or an SD card), by default
    `Documents/FUTO Notes`: visible in the stock Files app + survives uninstall.
    The picker is the app's own because the notes engine works on real paths
    under the All-files grant, and the system folder picker returns URIs.
    A picked folder comes back to the storage screen on the Device option, whose
    button then reads Use “<folder>”: only that press switches, and any
    confirmation comes after it. The folder's change button works only while
    Device storage is selected.
    Needs the "All files access" (`MANAGE_EXTERNAL_STORAGE`) permission,
    requested behind a rationale screen shown before the system dialog, and
    before the picker opens. Android 11+ only. A chosen folder is opened in
    place, like a desktop custom folder: its files are never renamed (no `.txt`
    import), it is never recreated once gone, and Full reset removes only its
    notes and the app's own files there. Browsing to the default path and pressing
    **Use** also adopts that folder. **Use the default folder** selects the app-owned
    folder, which is created when confirmed on first run and shows the missing-folder
    screen if it disappears while the app runs. → `NotesStorage.deviceRoot`, `LocalNoteStore::adopted`
    After Android finds the vault missing, the recovery screen stays open until
    the user taps **Try again** or chooses another folder. For a usable returned
    folder, **Try again** saves the editor's pending title and body before
    relaunching. If saving fails, relaunch requires confirming **Discard edits**.
    → `retryMissingNotesFolder.kt`
    While a vault is open, Android re-reads it on return to the app and projects
    what another app added, changed or deleted into the list
    and the open editor, as a peer's sync change would be; it never removes a
    folder another app emptied. An outside edit that keeps the file's modified
    time is not seen until something else changes it. → `NotesStore.rescanForeground`,
    `LocalNoteStore::refresh_disk_changes`
  - **App storage** — `Android/data/<pkg>/files/futo-notes`: no permission, but
    invisible to the stock Files app on Android 11+ and deleted on uninstall.
    Switching modes migrates the whole vault (including the `.futo` sync state)
    and relaunches. The switch blocks editor/store writes—including image-picker
    and clipboard image files—and pauses live sync. It waits, behind the
    blocking overlay, for a vault write in progress to finish, because an image
    write completes with a later editor insertion that must be accepted by the
    originating native session before the storage gate opens. A newly queued save
    is rejected once migration is latched. Once migration is latched, accepted
    native input drains to a checkpoint and new input pauses.

    > **Gap:** _(Android)_ The native migration gate drains accepted input and pauses
    > new input, but visible feedback that typing is paused has not been checked at runtime.

    That same synchronous latch makes an Activity `onStop` unable to abort live
    sync before the migration's graceful sync stop completes. Editor navigation
    checkpoints the latest session before leaving; Settings is reached only after
    that navigation commit. A dirty attachment retained by an unexpected editor
    disposal is additionally checkpointed under the migration gate before staging.
    Migration uses the native session checkpoint callbacks registered by the controller.
    The engine copies vault files as-is, including any old `.crashlogs`.
    A copy of an adopted folder records that legacy text import is complete,
    so opening the copy in App storage leaves `.txt` files alone.
    The engine verifies every relative path and digest, fsyncs the copy and the
    destination-parent chain after installation. Before each authority
    transition it records a fsynced, atomically replaced app-private journal.
    `PREPARED` makes the old root authoritative after a crash and records
    which copy can be resumed.
    `FINALIZING` is written before source cleanup. Its versioned journal records
    whether policy forbids removing the source (with backward-compatible V1
    decoding). The destination has already been fully verified at this point, so
    recovery promotes it when cleanup of a removable source was interrupted and
    retains the still-present source as a backup. A source-removal-forbidden
    Device migration instead safely rolls back to its still-present source if
    activation was not durably recorded.
    `ACTIVATED` makes the verified destination authoritative even if the
    SharedPreferences commit result is ambiguous. A late source edit yields
    `DESTINATION_CHANGED`, aborts activation, and keeps the old root visible.
    Because external writers to shared Device storage cannot be fenced, a
    successful switch away from Device storage retains that source as a backup
    after activation instead of deleting it through a check-then-delete window.
    _(Android)_ A switch keeps running when its activity is recreated part-way
    (a fold, a density change), and ends as it would have: a restart into the
    destination, or the source kept. The recreated activity runs startup
    recovery and opens a vault only once the switch has ended. →
    `MainActivityStorage.performSwitch`, `RunningStorageSwitch`
    Other cleanup failures may likewise retain the source as a backup. Recovery
    distinguishes a present or proven-absent source from storage that is
    unmounted, permission-denied, or otherwise uninspectable; an unavailable
    source never authorizes destination promotion. A failed copy/verification
    keeps the old mode/root active, preserves the prepared copy record for retry,
    and reports the failure.
    A copy requires pending title renames and dirty drafts to be saved. Opening
    another folder after either save fails requires confirmation to discard the
    unsaved edit. Clean editors need no write to allow the switch.
    For an occupied destination,
    the engine resumes a copy only when the durable journal records that switch
    in progress and the full manifest matches, including any generated
    text-import marker. Other occupied folders use the open flow. A chosen
    destination must still exist before staging and at installation. App
    storage and the default Device folder may be created. An
    existing empty source directory is a valid switch, but a missing or
    non-directory active root is a failure (never interpreted as an empty
    vault). The move is transparent to sync because the object map is keyed by
    relative filename. →
    [sync.md](../sync.md), Android `storage/`, `MainActivity.performSwitch`,
    `NotesStorageTest`, `futo-notes-store::vault_migration`
- **No silent relocation of existing installs.** An Android install that predates
  the picker is grandfathered on its legacy internal location
  (`filesDir/futo-notes`); it gains Files-app access only by opting in via
  Settings (which migrates). An update must never repoint an existing vault out
  from under the user.
- **Dev/prod guard for Device storage:** the public Documents folder is not
  package-scoped, so debug builds use `Documents/FUTO Notes Dev` while release
  uses `Documents/FUTO Notes` (App/Internal modes already isolate via the `.dev`
  applicationId). → [Data safety](data-safety.md#data-safety)
- **Dev/prod guard for a chosen folder:** a folder can be chosen on desktop and
  Android, and no app can read another's preferences, so the folder carries the mark:
  a hidden `.futo-notes-owner` in its root holds the identifier (applicationId, Tauri
  identifier) of the build that opened it, written whenever a folder is opened.
  Only a dev build (identifier ending `.dev`) is ever refused: it refuses a folder
  whose mark names a production install, or that has a production mark on any folder
  above it or at any depth below it (a bounded walk over real subfolders, dot-folders
  and symlinks skipped; hitting the cap, 1000 folders, refuses with its own reason),
  at pick, at launch and on every later open (Try again, a return to the app, each
  desktop command, each sync cycle, connect and disconnect). A production build is never refused by a mark, so a stray dev mark
  cannot lock a user out of their own notes, and it writes its own: **production's
  claim wins over a dev mark** (a production build that opens a folder a dev build
  marked first re-marks it as production, and from then on every dev build refuses it,
  even with production sync state in it), never the reverse. A dev build never
  overwrites a production mark, and no build writes through a mark that is a
  symlink or not a regular file (a dev build refuses that folder; a production build
  leaves the mark as it found it); the first mark is created exclusively, so two builds
  opening an unmarked folder at once cannot both write, and a re-mark is written
  atomically. A mark that is empty (a crash between creating it and writing it) or
  holds no identifier counts as **no mark**, in every adapter: beside sync state it is
  the unmarked-synced refusal. The checked path is the
  resolved one, so a symlinked ancestor does not hide a mark. An unmarked folder is the
  user's, except that a dev build refuses one that already holds sync state, on the
  folder, above it or below it (it may be a production folder from before marks), other
  than its own default folder or anything inside `FUTO_NOTES_DATA_DIR`. A dev-identifier
  build defaults to `fake-notes` even in release mode (the localdev build is
  `com.futo.notes.dev`), never the production `futo-notes`. A saved folder refused at
  launch is not opened: Android falls back to its default folder, forgets the self-hosted
  sync password (the default folder must not sync to the refused folder's server; the
  user reconnects), clears the saved folder preference (credentials entered later cannot
  attach to the refused folder) and says why, for a marker refusal and for a saved path
  the storage rules reject (the production default, or a path around it) alike; desktop
  shows the unavailable-folder banner and its JS filesystem adapter is never handed the
  refused folder. The check also runs where a dev build destroys or overwrites: a Full
  reset (desktop and Android) asks it first, and the desktop's recursive clear reads
  dot-folders too, so a production vault anywhere beneath the folder, hidden or not, stops
  it; an open editor's save asks it before every write and, refused, keeps the draft in
  memory as a failed save. A production build installs none of this. An App-to-Device
  migration marks the verified copy (a mark that cannot be written fails the move) and
  runs the same launch check on the populated copy, its folder cap included, before the
  source is removed; a copy the next launch would refuse is not switched to and the source
  stays, with the reason shown. iOS has no folder choice. The rule is Rust `futo_notes_core::files::folder_owner`, mirrored by Android
  `FolderOwner`, pinned by `tests/conformance/folder-owner.json`.

> **Gap:** Android pre-11 (API < 30) devices can't use Device storage (All-files
> access is an API-30 mechanism) — they only get App storage, so their vault is
> not visible in a file manager. _(Android)_

> **Gap:** _(iOS)_ The vault folder is fixed and not a user-pickable arbitrary
> directory (desktop and Android allow a custom folder), and there is no iCloud
> Drive vault option. Both are possible follow-ups.
