## Note actions (menu)

- An open note's overflow menu offers: **Copy file path** (full filesystem path to
  clipboard), **Export to PDF…** _(desktop)_, **Move to folder**, **Delete note**.
  → NoteWorkspace.svelte note menu, `createCurrentNoteActions.svelte.ts`
- "Export to PDF…" stays on offer while the vault is unusable: it only reads the open note.
  _(desktop)_
- "Export to PDF…" opens only the OS save dialog (no print dialog), suggesting the note's
  title plus `.pdf`, untransformed (`grocery list` → `grocery list.pdf`). _(desktop)_
  → `src/lib/platform/tauri/exportPdf.ts`
- The dialog opens in Documents on the first export, then in the folder the last export went
  to, until the app quits; never in the vault. _(desktop)_
- Cancelling the dialog does nothing. A written PDF toasts "Exported to PDF" and is not
  opened; a failure toasts "Couldn't export to PDF: <reason>". _(desktop)_
- A note opened while an export runs, even when the person switches back before it ends,
  fails it with "Couldn't export to PDF: the open note changed during the export" and leaves
  no PDF (one already printed is removed): a PDF never pairs one note's title with another
  note's body. _(desktop)_ → `src/app/createCurrentNoteActions.svelte.ts`
- Every picture in the note, near the screen or not, is loaded and settled before the note
  prints, a picture the app already holds included, so every page of the PDF is drawn.
  _(desktop)_ → `src/features/editor/desktop/pictureLoading.ts` `loadAll`,
  `tests/desktop-pdf-export-stories.mjs`
- On Linux, an export whose pages print blank (nothing drawn on any page) is printed once more
  after the note makes itself ready again; blank again, it fails with "Couldn't export to PDF:
  the printed pages came out blank; try again" and leaves no PDF. A blank PDF is never saved
  silently. _(desktop)_ → `apps/tauri/src-tauri/src/pdf_export/blank_print.rs`,
  `src/lib/platform/tauri/exportPdf.ts`
- The PDF is the open note as the editor shows it, its unsaved draft included: the title at
  the top of page 1, then the body, in the same fonts, sizes and spacing, always on the light
  palette whatever the theme. The window does not change while it prints. _(desktop)_
  → `src/styles/print.css`, `desktopPrint.css`, `apps/tauri/src-tauri/src/pdf_export.rs`
- Left off the PDF: the tag bar, front matter, the caret, the selection, and every control
  (a code block's copy button, table grips, the format toolbar). Checkboxes print as they are
  ticked; a code block keeps its name and language as text. _(desktop)_
- Every picture in the note is embedded, loaded first even when it was never scrolled near;
  one that cannot load prints as its label, as on screen. _(desktop)_
- Long code lines wrap, and a wide table shrinks to the page width with its cells wrapping:
  nothing is cut off at the page's side. _(desktop)_
- Pages are the system's default paper (Letter in the US, A4 elsewhere) with 18 mm margins,
  no headers, footers or page numbers. A page never breaks through a line, a table row or a
  picture, and a heading never ends a page: it moves on with the lines after it, a picture
  under it included. A table's header row never ends a page either: it moves on with its
  first row. _(desktop)_ → `src/features/editor/desktop/printKeeps.ts`, `desktopPrint.css`
- The PDF's text is selectable and searchable, and its document title is the note's title.
  An empty note prints one page holding its title. _(desktop)_
  → `tests/desktop-pdf-export-stories.mjs`
- A link or web address that opens outside the app is a clickable link in the PDF to its
  address; note links and wikilinks print as text. A link that wraps is clickable on every
  line and page it is printed on. _(desktop)_
  → `src/features/editor/desktop/lineSegments.ts` `createSegment`,
  `tests/desktop-pdf-export-stories.mjs`
- On Linux, where WebKitGTK writes a PDF with no links, the export finds each link's printed
  text in the PDF and adds its link there, appended to the file without changing how any page
  looks. A link it cannot find where it is printed stays plain text: it is never linked
  elsewhere, and the export still succeeds. A WebKitGTK that writes links itself gets none
  added. _(desktop)_
  → `apps/tauri/src-tauri/src/pdf_export/link_annotations.rs`
- "Move to folder" opens a folder picker (root "Notes" + folder tree, nesting
  shown); picking a destination moves the file, keeps the note open under its
  new id, and rewrites backlinks. → FolderPickerModal.svelte
- Move and Delete act on the note the action was started for, not on one selected
  while the action's own save flush runs. Holds for the sidebar's right-click menu
  too. _(Tauri)_ → `noteActionTarget.ts`, `createCurrentNoteActions.svelte.ts`,
  `sidebarFolderMutations.ts`
- They follow that note through the identity a save gave it — the rename a title
  edit commits — so renaming a note and then moving or deleting acts on that file. This holds
  whichever way the race falls: the menu captures the pre-rename id, and the
  commit may land either before or after the action begins. _(Tauri)_
- They act on nothing, and toast "That note is no longer available", when the
  picked note disappears for any other reason (a sync pull or an external delete
  mid-action) — never falling through to whatever note is open by then. _(Tauri)_
- "Delete note" asks for confirmation, then deletes the file. _(Desktop)_ routes
  through the OS trash — recoverable via the OS trash; on macOS through Finder, so
  the Trash offers "Put Back", unless Finder does not answer within a few seconds
  (a locked screen, a pending permission prompt), when the system trash takes it
  at once without Put Back — falling back to permanent
  delete if the platform trash is unavailable (e.g. headless CI). In a Flatpak
  sandbox the host trash directory is unreachable, so a delete inside the vault the
  sandbox was granted routes through the `org.freedesktop.portal.Trash` portal
  instead, with the same permanent-delete fallback. _(iOS, Android)_ delete
  notes permanently; there is no trash in the native note-delete UI flow.
  Sync is unaffected either way — the file
  leaving the vault tombstones the note on the next sync exactly as a
  permanent delete would. Deleting the only note in a folder prunes now-empty
  ancestor folders on every platform. Desktop supplies the trash policy to the
  shared local-note store; native shells delete directly. →
  `futo-notes-store::LocalNoteStore::delete_with`, `local_notes_delete`
- _(Desktop)_ The confirmation says what the active vault can actually recover:
  "This action cannot be undone." where a trash exists, and "This deletes the file
  for good — it does not go to the trash." on a vault with no reachable trash. It
  never implies a recovery the vault cannot deliver. _(iOS, Android)_ always say
  "This action cannot be undone.", which is exact — those shells have no trash by
  design. → `vault_status.deletesArePermanent`,
  `src/features/notes/deleteConfirmation.ts`
- _(Desktop, Flatpak only)_ A notes folder picked inside the sandbox has **no
  trash at all**: `org.freedesktop.portal.Trash` declines a document-portal path
  outright, while taking the same file under `$HOME`. Deletes there skip the
  doomed portal call and hard-delete, and the confirmation says so. Verified
  against a live portal by
  `system_trash::tests::portal_trash_declines_a_document_portal_path`. →
  `system_trash::deletes_are_permanent`

- _(Desktop, Flatpak only)_ **A deleted folder's emptied shell never reaches the
  trash**, even on a vault whose notes do: the Trash portal accepts only regular
  files (a directory cannot be opened `O_RDWR`, and the portal declines the
  `O_PATH` descriptor — pinned live by
  `system_trash::tests::portal_trash_declines_a_directory`). Notes are always
  moved to the parent first, so what is permanently removed is the emptied tree
  plus any stray non-note files inside it — and the confirmation says so:
  "… Anything else inside it is deleted for good." A non-Flatpak desktop build
  trashes the shell through `trash::delete` and asks the plain question. →
  `system_trash::folder_deletes_are_permanent`, deleteConfirmation.ts
  `folderDeleteWarning`
- A note row in the folder tree offers Rename / Move to folder / Delete via
  context menu (desktop right-click / mobile long-press). → FolderTreeView.svelte
- _(desktop)_ **A note row renames inline**, by the same three gestures as a
  folder row: double-click, F2 on the focused row, or the context menu's
  **Rename**. The field opens seeded with the current name and selected; Enter
  commits, Escape cancels, and clicking away commits. The typed text becomes the
  filename verbatim — trailing whitespace aside, nothing is prettified (AGENTS.md
  M2) — and the rename is one `move` mutation through the shared store, so
  backlinks, the open tab, and the note cache follow it. Illegal names are
  rejected with the shared title rules and messages ("That character can't be
  used in a note title", "A note with this name already exists"), never
  sanitized into a different name. → FolderTreeNoteRow.svelte,
  TreeRowRename.svelte, sidebarFolderMutations.ts `renameSidebarNote`
- The native editor menus reach parity: **Android** ⋮ offers Move to
  folder… / Copy file path / Delete note (Share is a dedicated top-bar
  action); **iOS** ⋯ offers Rename / Move to Folder… / Copy File Path /
  Share / Delete Note. A move keeps the note open under its new id; the same
  `NoteStore.moveNote` workflow relinks backlinks. **Every destructive delete on the
  native shells asks for confirmation** ("Delete this note? This action
  cannot be undone.") — editor menus, list rows, swipe actions, and search
  results alike (verified on emulator + simulator 2026-06-09). →
  textfirst/TextFirstEditorScreen.kt, TextFirstNoteScreen.swift, ConfirmDialog.kt
  > **iOS native**: the delete-note and delete-folder confirmations render as a
  > centered, non-anchored card (a transparent `fullScreenCover`), never as an
  > arrow popover. `.confirmationDialog`, attached at a container view far from
  > the swiped/long-pressed row, could render as a popover anchored to that
  > container in a regular-width horizontal size class (some large iPhones) —
  > pointing the arrow at an unrelated row instead of the one being deleted
  > (fixed 2026-07-22). The editor menu uses the same presentation, and opening
  > its cover does not trigger editor-leave draft cleanup. →
  > DestructiveConfirmDialog.swift, NoteListView.swift, TextFirstNoteScreen.swift
- **iOS native** note rows expose **Move to Folder…** and **Delete** via
  long-press context menu / swipe actions; the move sheet lists Root and every
  folder, and the move is applied on disk immediately (verified 2026-06-09).
  The sheet does not create folders: it could not show where a new one would
  go (dropped 2026-10-19). → NoteListView.swift
- *(iOS)* Tapping a note, folder, or search-result row's swipe Delete action only opens confirmation: neighboring rows keep their positions throughout presentation. Cancel preserves the list; rows disappear or move only after confirmed deletion commits. → FolderContentsView+List.swift, NoteListView.swift
- **Android native** note rows expose the same Move to Folder… / Delete via
  long-press; the move sheet matches iOS (Root and every folder, no folder
  creation) and applies the move + backlink relink immediately, with a
  "Moved to {folder}" toast. Its shared file placement falls back down the
  no-replace install chain when Android storage rejects hard links — an atomic
  no-replace rename on Android 11+, an exclusive create plus copy on the
  Android 9/10 sdcardfs that rejects flagged renames too (see app.md) — so
  create/move never
  overwrites a note that appears concurrently (verified on emulator 2026-07-21;
  race regression added 2026-07-21). →
  NoteListScreen.kt, FolderPickerSheet.kt
- Android note delete/move actions consume an explicit committed/failed store
  outcome. Success toasts, editor navigation, note-id changes, and move-sheet
  dismissal occur only after commit. On failure the editor/list and current
  folder identity remain in place, the move picker stays open for retry, and a
  failure toast states that the note was not deleted or moved. The New Folder
  dialog also dismisses only after a committed create; failure leaves it open
  for retry and shows a failure toast. →
  NotesStore.kt, textfirst/TextFirstEditorScreen.kt, NoteListScreen.kt,
  NoteActionCompletionTest
- Android's FAB → New note consumes the same explicit outcome: the editor opens
  only on a committed create, and a failed create says "Couldn't create note.
  Try again." rather than leaving the list unchanged with no message — the
  silence github#13 reported. → NotesStore.kt `createNote`, NoteListScreen.kt
- **Both native shells create notes as quick capture** (iOS compose button;
  Android "+" FAB): an "Untitled" note is created in the current
  folder and the editor opens with the **body** focused — no blocking title
  prompt, keyboard straight on the note text (desktop parity). An **untouched**
  quick-capture note — opened brand-new, never renamed, body still empty — is
  **discarded on back-out** so nothing is left behind. Desktop does the same: it
  creates the note when the new tab opens and deletes it, untouched, when the
  user switches note, closes the tab or goes home. →
  NoteListView.swift / TextFirstNoteScreen.swift `onDisappear`, NoteListScreen.kt /
  textfirst/TextFirstEditorScreen.kt `onDispose`, createNoteLoader.ts / noteSession.svelte.ts
- **A new note opens with the caret in the body and the keyboard up**, on a warm editor and on the first note after a cold launch. Native screens request focus on their text view when the new-note session is ready; the desktop New note path likewise focuses the body. → apps/ios/Sources/Editor/TextFirst/TextFirstNoteScreen.swift `show`, apps/android/app/src/main/java/com/futo/notes/textfirst/TextFirstEditorScreen.kt, src/features/notes/createNoteLoader.ts `load`
- **Both native shells have an inline, tappable title field** above the editor
  body (iOS via a `UITextField`-backed `TitleTextField`, Android via a
  `BasicTextField`); tapping it edits the title in place and renames the file,
  debounced (500 ms). Tapping a title that is still the auto-assigned
  placeholder — "Untitled" or a dedup "Untitled-N" — **selects the whole title**
  so the next keystroke replaces it; tapping any other title places the caret at
  the tapped character. iOS also keeps a ⋯ → Rename alert as a secondary path. →
  TitleTextField.swift `TitleTextField` / `isPlaceholderTitle`,
  textfirst/TextFirstEditorScreen.kt `isPlaceholderTitle`
- **Return in the title moves on into the body**: the caret goes to the note body and the keyboard stays up, so typing continues straight into the note. The title never takes a newline; its pending rename still commits through the title workflow. iOS hands first responder to the native text view, Android's Next action focuses the native editor, and desktop Enter focuses its editor. → apps/ios/Sources/Notes/Editor/TitleTextField.swift `textFieldShouldReturn`, apps/ios/Sources/Editor/TextFirst/TextFirstNoteScreen.swift `onSubmit`, apps/android/app/src/main/java/com/futo/notes/textfirst/TextFirstEditorScreen.kt, src/features/notes/createNoteTitleController.svelte.ts
- **While the title field is focused, only typing changes it.** A title the app
  commits meanwhile — a rename that trimmed or suffixed what was typed ("jkl "
  saves as `jkl.md`, "con" as `con_.md`), a move, a sync rename, a conflict
  copy — shows once the field loses focus; typing before then discards it. A
  rewrite mid-typing moved the caret: "abc", a pause, then "def" came out
  "defabc" (Android), and "jkl ", a pause, then "mno" came out "jklmno" (Android,
  desktop). Verified on the Android emulator (API 36) and desktop (macOS)
  2026-10-05. → NoteTitleField.kt `TitleFieldState`, TitleFieldStateTest.kt,
  src/features/notes/noteSession.svelte.ts `showCommittedTitle`,
  TitleTextField.swift `updateUIView`
- **A title longer than the screen never widens the editor** on any of the
  three apps. The title field takes the width of the editor column and no more,
  so an over-long title is cut off at the column edge rather than pushing
  itself — or the note body beside it — off-screen; while editing, the field
  scrolls to follow the caret. How the overflow reads differs by platform and
  is cosmetic: iOS ellipsizes the unfocused title, Android clips it mid-glyph.
  iOS needs `TitleTextField.sizeThatFits` to report the proposed width, because
  a `UIViewRepresentable` otherwise sizes itself to the text's natural width and
  drags the whole editor VStack with it; Android
  and desktop are pinned declaratively (`fillMaxWidth()`, `width: 100%`).
  _(verified iOS simulator + Android emulator 2026-07-27)_ →
  TitleTextField.swift, TitleTextFieldLayoutTests,
  textfirst/TextFirstEditorScreen.kt `BasicTextField`, NoteWorkspace.svelte `.title-input`
- **The native title fields detect and reject illegal titles, matching desktop.**
  A forbidden filesystem char (`< > : " / \ | ? *` or a control char) is stripped
  in place as you type, with a transient (~2 s) warning "That character can't be
  used in a note title"; a leading/trailing dot or a >200-char title shows a
  persistent warning and blocks the rename (_(native shells)_ title input is
  capped at 200 characters instead, a paste trimmed to fit); a title that
  duplicates another note in the same folder (case-insensitively) shows "A note
  with this name already exists" and blocks the rename, never the body save; an empty title is left un-renamed. The rules + messages come from the
  shared `validate_title` exposed over FFI (futo-notes-ffi) — the same
  conformance-locked source as desktop's `validateTitle`; only the forbidden-char
  input filter is mirrored locally per shell. → futo-notes-ffi `validate_title`,
  TextFirstNoteScreen.swift, textfirst/TextFirstEditorScreen.kt;
  desktop NotesShell.svelte /
  noteSession.svelte.ts `handleTitleInput`
- **The canonical title→filename sanitizer produces a name legal on EVERY
  platform.** `sanitizeTitle` strips the visible filesystem delimiters plus the
  full Unicode Cc control category, then repeatedly removes surrounding
  whitespace and leading/trailing dots until the result settles (Windows drops
  trailing dots; a leading dot makes a hidden dotfile the vault scan skips).
  Dot-and-space-only inputs become `Untitled`; Windows device names are
  de-reserved (`CON`→`CON_`, `CON.bak`→`CON_.bak`). No client therefore mints a
  name a Windows peer cannot hold, and the sync boundary reuses the exact same
  function to HEAL such names on ingress. It is deterministic + idempotent.
  The reviewed goldens and broad differential corpus lock TS↔Rust
  (`sanitizeTitle` / `sanitize_title`). → packages/editor `filename.ts`,
  futo-notes-core `files::sanitize_title`;
  tests/conformance/{filename.json,title-rules-differential.mjs}
- **Android native**'s top-bar New-folder action shows a name dialog that sanitizes
  via the shared rules and rejects case-insensitive sibling duplicates inline
  (verified on emulator 2026-06-09, as a FAB-menu item then). →
  NoteListScreen.kt, NewFolderDialog.kt
