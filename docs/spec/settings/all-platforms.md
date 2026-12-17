## All platforms

- **Theme**: Light / Dark / Auto. Auto follows the system setting; selecting a
  theme applies immediately (no restart) and persists across restarts. On
  desktop, Auto asks the OS directly (the desktop portal on Linux, the released
  window on macOS and Windows) and tracks later changes via the window/portal
  theme-change event — the webview's own `matchMedia` echoes the app's own last
  pin, so it is never the source of truth for Auto. →
  SettingsScreen.kt (SharedPreferences `theme_mode`) _(Android)_;
  theme.ts / createAppBootstrap.svelte.ts / SettingsScreen.svelte _(Tauri)_
- **Language** follows [localization.md](../localization.md). Desktop and Android
  provide a System-first language dropdown and apply changes immediately. iOS
  provides a row that opens the app's system Settings instead of an in-app
  dropdown. Both native rows carry a globe icon. The selection is local to the
  device and never syncs.
- On Linux desktop the current theme and later theme changes come from
  `org.freedesktop.portal.Settings`; startup uses `ReadOne` with a `Read`
  fallback, so Auto starts in the desktop's current appearance rather than
  waiting for a later signal. → desktop_settings.rs, theme.ts
- The app never follows the desktop accent color: `--color-primary` and the
  tokens derived from it stay FUTO brand orange on every platform, so only the
  light/dark choice is shared with the desktop. → theme.css,
  AppearanceSettingsSection.svelte
- The app version is shown.
- **License**: the License card (Unlicensed / Licensed / Expired, Buy, Enter
  license key, Remove) follows [license.md](../license.md). On the native shells it
  is the first thing at the top of Settings; on desktop the ambient label lives in
  the list view and opens Settings here. _(desktop)_ The License section sits
  after Updates and before the Danger zone, and **Full reset** clears the stored
  license along with every other preference. →
  `src/features/license/LicenseSettingsSection.svelte`, SettingsScreen.svelte
  (`initialSection`), `deleteAllNotes` in `src/features/notes/notes.svelte.ts`
  _(android)_ The License group is the first group of `SettingsScreen`, and the
  Danger-zone confirm clears the stored license with the vault. →
  `apps/android/app/src/main/java/com/futo/notes/ui/LicenseSettingsSection.kt`,
  `SettingsScreen.kt`, `license/LicenseModel.clearForFullReset`
- A Full reset that cannot remove an entry in the vault folder, at any depth,
  still removes every other entry it can; the folders holding what it could not
  remove stay, and nothing is rolled back. → `LocalNoteStore::reset`,
  `vault_fs::clear`
- After a Full reset that failed partway, a message says it didn't finish
  ("Full reset didn't finish"), counts the notes still in the vault ("3 notes
  couldn't be deleted. They're still in your notes."; "Some files in your notes
  folder couldn't be deleted." when only other files are left, or when a folder
  left cannot be read so no count is exact), then the likely cause and, as its
  own paragraph, what to do, ending "then run Full reset again". The cause is
  per platform: _(desktop)_ another app using the files or a read-only notes
  folder; _(iOS)_ locked or read-only files, deleted from the FUTO Notes folder
  in the Files app; _(Android)_ lost access to the notes folder, with
  "All files access" to check for Device storage. Rust counts the notes left
  (`ResetError::Incomplete`). → `LocalNoteStore::reset`,
  fullResetFailureMessage.ts, iOS `FullResetFailureAlert`, Android
  `FullResetFailureDialog`
- A Full reset that fails before removing anything shows the generic message
  ("Full reset failed. Your notes and settings may not have been fully
  removed."). The exception is a dev build's reset refused by the folder owner
  check asked before anything changes (desktop and Android): it shows "Full
  reset didn't run. Nothing was removed." and why. A refusal at the wipe itself
  (the folder changed hands after the check) comes after sync was stopped and
  shows the generic message. → fullResetFailureMessage.ts, Android
  `FullResetFailureDialog`
- The message is a dialog with a Close button that stays up until closed:
  _(native shells)_ an alert; _(desktop)_ the app's standard dialog over
  Settings. → SettingsFailureDialog.svelte
- _(native shells)_ Before that message, the note list and folders show the
  notes that survived, except after a wipe refused by the folder owner rule:
  that folder is another build's, so it is not scanned or rescanned. → iOS
  `NotesStore.fullReset`, Android `NotesStore.deleteAll`
- _(desktop)_ Leaving that message, whichever way (its Close,
  Escape or the backdrop), reloads the app, as a finished reset does, so tabs,
  the open editor and the note list restart on what survived. →
  SettingsScreen.svelte (`close`), app/resetAllNotes.ts `reloadAfterFullReset`
