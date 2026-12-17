## Native shells

Both native shells have a full Settings surface (Android: note-list top-bar
gear → Settings; iOS: nav-bar gear → Settings sheet — the cloud button still
opens the Sync sheet directly). Verified on emulator + simulator 2026-06-09. →
SettingsScreen.kt _(Android)_, SettingsView.swift _(iOS)_

- **Sync** group: a single **"Sync"** entry — a cloud icon, the
  connected-vs-local status, and a SYNCED / LOCAL badge — routes to the Sync
  screen. This one entry is the whole Sync surface: there is no separate
  account header above the group, and no separate "Server" row. Tapping it
  opens the Sync screen; when no server is connected yet, that screen points
  the user at the FUTO Notes server repo (see sync.md). The row said
  "Self-hosted sync" until hosted sync existed; it is now just "Sync", because
  self-hosting is one of the two things behind it. →
  `settings.sync.label`, SettingsScreen.kt _(Android)_, SettingsView.swift _(iOS)_
- **Sync screen, with hosted sync built in** _(iOS)_: a build carrying the
  `FUTO_HOSTED_SYNC` compilation condition — every Debug build, and the internal
  TestFlight archive — leads that Sync sheet with the hosted wizard ("Log in with
  FUTO", the subscribe / create-vault / recovery-key / unlock steps, the account
  card, and the two refused-write banners) and discloses today's server URL and
  password fields under **"Use my own server"**. The disclosed rows are the same
  `SelfHostedSyncSections` a flag-off build renders, so a self-hoster sees the
  identical screen either way, and with the flag off nothing about the Sync sheet
  changes. A device with a connected self-hosted session or a saved password
  opens the sheet with "Use my own server" already disclosed. Behavior is specified once, in
  [sync.md](../sync.md) "Hosted sync". →
  HostedSyncSections.swift, SyncView.swift, HostedSyncBuild.swift
- **Sync screen, with hosted sync built in** _(Android)_: the same, on the Sync
  screen reached from Settings → Sync, gated by `BuildConfig.HOSTED_SYNC` — every
  debug build, and a release build made with `FUTO_HOSTED_SYNC=true`. The
  disclosed rows are the same `SelfHostedSyncSections` a flag-off build renders.
  A connected self-hosted session or a saved password opens "Use my own server",
  including when the session connects after the screen opens. The person can
  still close the panel.
  The screen scrolls, because the wizard's steps are taller than the self-hosted
  form it replaced. →
  HostedSyncSections.kt, SyncManagerSelfHostedDevice.kt, SyncScreen.kt, HostedSyncBuild.kt
- **Experimental** _(iOS)_: a section above Danger zone with the Chat with notes
  toggle, the OpenRouter key and the system prompt, shown only on development,
  ad-hoc and TestFlight installs. Behavior is specified once, in
  [chat-with-notes.md](../chat-with-notes.md). → ExperimentalSettingsSection.swift
- **Appearance**: the Theme Light/Dark/Auto control from "All platforms"
  applies immediately, including to the open Settings sheet the user changed it
  from, in both directions (iOS: the scene's windows get an
  `overrideUserInterfaceStyle`, which every sheet, cover, alert and the editor
  WebView inherit — a root-level `.preferredColorScheme` left an
  already-presented sheet dark forever; persisted in UserDefaults
  `futo.themeMode` / Android SharedPreferences `theme_mode`; survives relaunch —
  verified via the crash-test relaunch). → Theme.swift `appearanceOverride`
  _(iOS)_
- **Language**: Android's dropdown reads and writes the operating system's
  per-app language setting on Android 13+, and stores the choice itself on older
  releases that have none. iOS's row opens the app's system Settings, where the
  operating system owns selection. Draft settlement follows the platform rules in
  [localization.md](../localization.md).
- **Storage**: a notes-directory path readout. On Android it is one row,
  **Storage location**, whose subtitle is the Device folder's path or "App
  folder · private"; it opens the picker as a Settings sub-screen — Back or its
  **Cancel** button returns to Settings and changes nothing (see nav.md). The
  option in use is marked **Current** (on first run, Device storage is marked
  **Recommended**). With Device storage in use, its card shows the folder and a
  swap button (with App storage selected, the dimmed card shows only its icon,
  and a press there selects Device storage like anywhere else on the card);
  otherwise choosing Device storage turns the bottom button into
  **Choose a folder for your notes**. Either opens the folder picker after the
  All-files grant: it starts at the storage spaces; back goes up one folder and
  is always shown (disabled at the top), and X leaves the picker. A strip names
  the current folder, its row is marked, and **Use** is off inside it. A small
  **Use the default folder** button names the default path; it is hidden while
  the default folder is the current one. Use is refused, with
  the reason shown, at the top of a storage space, in the `Android` folder, in a
  folder FUTO Notes cannot create files in (tried only when Use is pressed, so
  browsing writes nothing), and in a dev build in, inside, or
  above the production `Documents/FUTO Notes` (M3; compared by real path). Separate
  apps cannot read each other's preferences, so every build that opens a folder
  writes `.futo-notes-owner` in it, holding its applicationId (a dotfile: never a
  note, never synced; a production build opening a dev-marked folder re-marks it as
  production, so a dev build refuses it afterwards, and an empty mark counts as no
  mark), and a dev build's picker also refuses, with the reason, a folder
  whose mark, or the mark of any folder above it or at any depth below it, names a
  production install (dev ids end in `.dev`): "Development builds can't use the
  production notes folder." A production build is never refused by a mark. A dev build
  also refuses an unmarked folder that already holds sync state, on it, above it or below
  it (which may be a production folder from before marks; its own default folder is
  exempt), and a folder it cannot verify (more than 1000 subfolders, or an owner mark that
  is a symlink). New folder is judged where the new folder would sit, so a production
  folder elsewhere under Documents does not forbid one. The check repeats on every open:
  at launch (the default folder too), Try again, a return to the app and a storage
  switch. A saved folder refused at launch is not opened (a marker refusal, or a saved path
  the rules above reject: the production default or a path around it): that launch uses the
  default folder, forgets the self-hosted sync password so nothing syncs to the refused folder's
  server, clears the saved folder so credentials entered later cannot attach to it, and
  says why. A dev build's Full reset and open editor's saves ask the same rule again before
  they write, so a folder swapped for a production one meanwhile loses nothing. A folder inside or above the current notes folder is not refused by
  the picker. Settings
  and missing-folder recovery refuse it after Use, even if the saved folder is
  absent, saying "You can't use a folder inside or around your current notes folder."; other apps' `Android/data`
  and `Android/obb` folders and unreadable folders cannot be opened. **New
  folder**, at the top of the list wherever a folder made there could be used,
  names a folder with the notes list's folder-name rules, makes it, and opens it;
  a dev build refuses to make the production folder, with the same reason as Use.
  Choosing another Device folder never copies: it asks with the same
  confirmation as an occupied target below (an empty folder says so), then opens
  the folder as it is and the old folder keeps its notes.
  An unusable folder at launch or a folder that disappears while the app runs
  shows a blocking recovery screen naming it. Other bootstrap errors show a
  vault-open error with **Try again**. Sync waits for successful bootstrap.
  **Try again** checks that the folder is usable, saves the open editor's pending
  title and body, and relaunches into the same folder. **Cancel** keeps a failed
  draft on the recovery screen and **Discard edits** allows the relaunch.
  A folder that returns on its own stays on the recovery screen until **Try
  again**. Startup completes interrupted renames, rebuilds the list, and restores
  sync using the saved credentials and checkpoint. → `retryMissingNotesFolder.kt`
  **Choose another folder** uses the onboarding All-files access rationale and
  grant before opening the Device folder picker if permission is missing.
  It uses the same destination check and preference commit as a Settings switch,
  checks for unsaved edits, drains sync, processes or discards raw crash reports,
  and relaunches. A chosen folder is never recreated. Before Android 11,
  **Use App storage** replaces the picker and may recreate a missing built-in
  App folder when it is already the saved location. → `StorageFolderHandoff`
  When either native shell detects a missing notes folder, live sync stops and
  releases its session after the active cycle finishes. iOS keeps its open editor
  and uses ordinary session restore after the folder is reopened. →
  `SyncManager+MissingNotesFolder.swift` _(iOS)_, `SyncManagerMissingFolder.kt`
  _(Android)_

  > **Gap:** _(Android)_ An edit made before the folder disappeared lives only in
  > memory until the folder returns, so it is lost if the process dies first.

  Changing Device/App storage into an empty place asks first, with the same
  confirmation as an occupied target below: the target reads "Empty folder", and
  a red line says the notes will be copied there and whether the place they
  leave keeps them (a Device folder does; App storage's copy is removed once the
  copy is verified, so its card is red, with a bin icon). Confirming shows a blocking "Copying notes…" state and relaunches
  only after the whole vault is verified and an app-private migration journal is
  durably activated.
  The journal is the authority across preference-commit ambiguity and process
  death. `PREPARED` selects the old root and records the copy for a possible
  resume. `FINALIZING` records that source cleanup has begun after the destination was fully verified; recovery selects
  that destination when a removable source is absent or still present, retaining
  a present source as a backup. A source-removal-forbidden Device migration
  instead rolls back to its still-present source until activation is durably
  recorded, leaving the copy eligible to resume. `ACTIVATED` selects the verified
  destination and may retain an
  uncleared source as a backup if final cleanup could not finish. A Device
  source is always retained as that backup because other apps can still write
  it outside FUTO Notes' migration gate. Unmounted or permission-denied storage
  is unavailable, not absent or present, and still fails closed. A late source
  edit aborts activation and keeps the current mode active. Failure before
  activation surfaces an actionable toast; a different non-empty destination
  is never merged into or deleted. _(Android)_ A copy is a new vault: before it
  starts, the hosted sign-in an earlier vault left at the destination path is
  forgotten; a failure there fails the switch. → `MainActivity.performSwitch`.
  Leaving the editor captures and
  persists-or-parks its latest live body before Settings can open; the migration
  then flushes any retained draft under the vault gate before staging. Native
  editor sessions drain already accepted input, including marked composition,
  and checkpoint under that same gate before staging; new editor input stays
  paused until failure resumes the original vault or activation restarts the app.
  A checkpoint or detach requested while migration owns the gate keeps its
  session and draft available for retry. Ordinary vault I/O leaves native note
  opening pending without blocking the shell or editor thread; disposal waits
  for that open and releases its attachment. The blocking overlay never depends
  on an attached editor WebView. → `NotesStoreMigration.kt`, `textfirst/EditorEngineStorage.kt`,
  `TextFirstMigrationTest`
  Every copied file keeps its modified time wherever the destination filesystem can carry
  one, so a storage change leaves Last Modified ordering and each note's
  displayed age unchanged; the copy is never failed over a timestamp.
  → `vault_migration::copy_file`
  Changing location and moving notes are separate operations, decided by what the
  target already holds. A switch between storage modes offers a copy
  confirmation for an empty target or for the matching destination of a copy
  the durable journal records as in progress. The engine verifies and reuses
  that copy, keeping the saved self-hosted password. Other occupied targets are
  opened as vaults — nothing is copied,
  merged, or deleted, and the previous folder keeps every note it has. Opening
  asks first, "Switch to using “<folder>”?": the current folder, muted, above
  the target, each with where it is and its notes and folders (subfolders
  included), the target's last change, and that the current notes stay where they
  are, because the target is often a backup an earlier switch left behind and
  its age is the only signal that its notes are older. Confirming shows a blocking
  "Opening notes…" state until the relaunch. The app drains live sync while
  keeping its session, rechecks the destination, and retires any migration
  journal before saving the new location, because the journal takes priority on
  launch. An unavailable destination or a journal that cannot be retired keeps
  the current folder. The new location and removal of the app-wide self-hosted
  password are committed together. A failed commit keeps the current folder
  and credentials and resumes its sync. A successful commit ends the old
  session. The confirmation says when a self-hosted password is saved.
  Hosted sync's sign-in is scoped to its folder and resumes when that folder is
  reopened. Copying into an empty folder first forgets any hosted sign-in
  already saved there and carries the source checkpoint. In-app adoption
  continues across Activity recreation. A target nested with the current
  folder is refused with its own reason. Startup reads the journal and storage
  preferences on `Dispatchers.IO` after the first composition. →
  `MainActivity.performSwitch`,
  `MainActivity.adoptExistingStorage`, Android `storage/` (`storageSwitchPlan`,
  `shownLastChanged`), `StorageSwitchDialog`, `futo-notes-store::vault_migration` (`inspect`);
  both directions and the occupied-target confirmation are guarded end-to-end on
  a device by `just test-android-storage` (`tests/android-storage-migration.mjs`)

- **About**: an open-source link (GitLab) and the app version.
- **Issue reporting**: "Share crash reports" toggle with a nested **"Send
  crashes automatically"**, plus a **"Send feedback"** row that pushes the
  feedback form. See app.md for the crash dialog flow, and "Feedback" below for
  the form. → iOS `FeedbackView.swift`, Android `FeedbackScreen.kt`
- **Danger zone — Full reset**: same modal-confirmation contract as the Tauri
  shell below — tapping **Full reset** opens a confirmation dialog
  ("Permanently delete all notes and app data? This cannot be undone."); only
  confirming there clears the vault and Android's private crash queue. In an
  Android Device folder the user chose, the vault wipe removes only its notes,
  regular sync state and text migration marker files at its root, and regular
  app working files (`.sf-wtmp-` and `.sf-bak-` with two or three decimal
  groups, including backup `.path` sidecars, and root-only `.sf-tomb-` claims
  with 64 hexadecimal digits and their sidecars). The chosen folder's
  `.crashlogs` is preserved. Reset clears committed rename intents and their sync
  scope after rename recovery, even without a sync client. Untracked rename
  staging is preserved. Folders emptied by these removals are pruned
  behind a blocking
  "Deleting all notes…" overlay (an interrupted folder rename is finished or undone first, so
  the user's files parked in `.local-renames/<tx>/folder` return to the vault and stay; a
  rename journal that cannot be settled stops the reset with nothing removed), with live
  sync paused and the connection + stored password dropped so a racing sync
  cannot resurrect files; the next launch reseeds the welcome note and stays
  LOCAL. Both native shells stop admitting store and sync work before awaiting
  sync shutdown and draining admitted mutations. Reset retires all live and
  retained draft owners, queued flushes, and stale projections; callbacks from
  retired editors cannot recreate wiped notes after admission resumes. Wipe
  failures are shown in an alert that stays up until closed (see
  [all-platforms.md](all-platforms.md)). → `FullResetTests`, `TextFirstLeaveTests`,
  `EditorDraftOwnershipTest`, native `NotesStore`.
  iOS presents a `.confirmationDialog`; Android presents the shared
  `ConfirmDialog` (Material 3 `AlertDialog`). (Modal confirm verified on both
  2026-06-30; the earlier two-tap arm/confirm was removed because a stray
  double-tap wiped everything too easily.)
  The Danger zone is **always the last section** in Settings — below every
  other section (including Updates) — so the destructive action never sits
  above routine settings.
- Debug builds add a "Test crash" row to exercise the crash pipeline, and an
  "Activate test license" row (license/out-of-scope.md).
