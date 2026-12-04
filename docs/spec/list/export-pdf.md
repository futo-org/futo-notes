## Export to PDF _(desktop)_

The open note's menu item "Export to PDF…" ([Note actions](note-actions.md)).

- "Export to PDF…" stays on offer while the vault is unusable: it only reads the open note.
  _(desktop)_
- "Export to PDF…" opens only the OS save dialog (no print dialog), suggesting the note's
  title plus `.pdf`, untransformed (`grocery list` → `grocery list.pdf`). _(desktop)_
  → `src/lib/platform/tauri/exportPdf.ts`
- The dialog opens in Documents on the first export (where the system names no Documents
  folder, on the suggested name alone, in the dialog's own default folder), then in the folder
  the last PDF saved from the dialog went to, until the app quits. A failed or canceled export, or one given a
  path without the dialog, leaves it where it was, and it never remembers the vault or a
  folder inside it (a symlinked spelling of the vault included). _(desktop)_
  → `apps/tauri/src-tauri/src/pdf_export.rs` `folder_outside`
- Cancelling the dialog does nothing. A written PDF toasts "Exported to PDF" and is not
  opened; a failure toasts "Couldn't export to PDF: <reason>", the reason in the app's
  language, followed by the system's own words in parentheses when it gave any; the app's own
  account of a failure goes to the log, never into the toast. _(desktop)_
  → `apps/tauri/src-tauri/src/pdf_export.rs` `PdfExportError`
- An export never destroys or partly overwrites a file already at its destination: the note
  prints into a file of its own in a hidden folder of its own beside it, and only a finished,
  checked print of the note still open replaces the file there, in one step. A failed, blank,
  unreadable or timed-out print, or a note change, removes only that file and its folder; a
  print that answers after the export gave up removes its own file and is never saved.
  _(desktop)_
  → `apps/tauri/src-tauri/src/pdf_export/jobs.rs`
- A PDF appears at its destination whole, in one step, or not at all: never written into
  place. Where the destination's filesystem has no one-step move that refuses a taken name,
  an export to a name nothing had fails ("the file couldn't be saved there", with the
  system's words) and leaves nothing there. _(desktop)_
  → `apps/tauri/src-tauri/src/pdf_export/jobs/install.rs`
- A destination chosen through the document portal (the Linux save dialog of a Flatpak
  install, which grants the chosen file but no folder beside it) exports too: the note prints
  into a hidden owner-only folder in the app's own runtime folder, and only once it is saved
  is the print copied into a hidden owner-only file beside the destination, which then
  replaces the file there in one step as above; a failed copy leaves the file there as it
  was and removes the hidden one. _(desktop)_
  → `apps/tauri/src-tauri/src/pdf_export.rs` `stage_in`
- No other user of the computer can read the note at any step: the hidden folder and the
  file in it are owner-only from the moment they are made (0700 and 0600), and the saved PDF
  is owner-only (0600) from the moment it appears, a new one or one replacing a file that
  others could read alike. On
  Windows they take the destination folder's access rules, as any file saved there.
  _(desktop)_ → `apps/tauri/src-tauri/src/pdf_export/jobs.rs`
- Only the file found at the chosen path just after the save dialog closed (the one the
  dialog asked before replacing) is ever replaced, told apart by its identity, not its name:
  if another app puts a different file there or rewrites that one while the note gets ready
  or prints, it is not replaced. Two exports (from two windows) that confirmed the same file
  replace it once: the first to finish replaces it, and the second finds the first's PDF
  there. A name nothing had when it was chosen, or a path given without the dialog (the
  agent's `ExportNoteToPdf`), never replaces a file, even one another app made there
  meanwhile. Each of those fails with "Couldn't export to PDF: a file with that name is
  already there" and leaves that file as it is. _(desktop)_
  → `src/lib/platform/tauri/exportPdf.ts`, `apps/tauri/src-tauri/src/pdf_export/jobs/install.rs`
  > **Gap:** the save dialog answers only a path, so the app reads the file's identity just
  > after it closes: a file another app creates or swaps in at that path in those few
  > milliseconds counts as the one the person confirmed. And the identity is read from the
  > file's details, not its contents (device, inode, size and modification time on Linux and
  > macOS; creation and modification times, size and attributes on Windows), so another app
  > rewriting the file in place to the same length and putting its old modification time
  > back goes unnoticed, and the export replaces it. Last, no system offers a rename that
  > replaces only a given file: a file another app swaps in between the export's final look
  > and its rename (microseconds apart) is replaced too. _(desktop)_
- One export runs per window, from the dialog until the print has answered (a timed-out
  print included): another asked for meanwhile fails with "Couldn't export to PDF: another
  export is still finishing", before any save dialog opens. _(desktop)_
  → `src/lib/platform/tauri/exportPdf.ts`
- An export starts only while the editor shows the open note and no note switch is pending;
  otherwise it fails with "Couldn't export to PDF: the note is still opening; try again".
  _(desktop)_ → `src/app/createCurrentNoteActions.svelte.ts`
- A note opened while an export runs, even when the person switches back before it ends, or
  the editor showing the note afresh (checked after every print, a blank one's reprint
  included, and again just before saving), fails it with "Couldn't export to PDF: the open
  note changed during the export" and saves nothing: a PDF never pairs one note's title with
  another note's body. _(desktop)_ → `src/app/createCurrentNoteActions.svelte.ts`
- Every picture in the note, near the screen or not, is loaded and settled before the note
  prints, a picture the app already holds included, so every page of the PDF is drawn.
  _(desktop)_ → `src/features/editor/desktop/pictureLoading.ts` `loadAll`,
  `tests/desktop-pdf-export-stories.mjs`
- On Linux, an export whose pages print blank (nothing drawn on any page) is printed once more
  after the note makes itself ready again; blank again, it fails with "Couldn't export to PDF:
  the printed pages came out blank; try again" and leaves no PDF. A blank PDF is never saved
  silently. _(desktop)_ → `apps/tauri/src-tauri/src/pdf_export/blank_print.rs`,
  `src/lib/platform/tauri/exportPdf.ts`
- On every OS, a print is parsed before it may be saved: output that is not a whole, readable
  PDF with at least one page (a print cut short included, even one that starts like a PDF)
  fails the export ("the printed file couldn't be read") and is never retried or saved.
  _(desktop)_ → `apps/tauri/src-tauri/src/pdf_export/readable.rs`
- The PDF is the open note as the editor shows it, its unsaved draft included: the title at
  the top of page 1, whole, wrapping onto as many lines as the page's width needs (never cut
  to the height the title field has on screen), then the body, in the same fonts, sizes and
  spacing, always on the light palette whatever the theme. The window does not change while it prints. _(desktop)_
  → `src/styles/print.css`, `desktopPrint.css`, `apps/tauri/src-tauri/src/pdf_export.rs`
- Left off the PDF: the tag bar, front matter, the caret, the selection, and every control
  (a code block's copy button, table grips, the format toolbar). Checkboxes print as they are
  ticked; a code block keeps its name and language as text. _(desktop)_
- Every picture in the note is embedded, loaded first even when it was never scrolled near;
  one that cannot load prints as its label, as on screen, and so does one still loading
  after 20 seconds: a picture never prints as nothing. _(desktop)_
- Long code lines wrap, and a wide table shrinks to the page width with its cells wrapping:
  nothing is cut off at the page's side. _(desktop)_
- Pages are the system's default paper (Letter in the US, A4 elsewhere) with 18 mm margins,
  no headers, footers or page numbers. A page never breaks through a line, a table row or a
  picture, and a heading never ends a page: it moves on with the lines after it, a picture
  under it included, however many blank lines lie between it and the first that prints. A
  table's header row never ends a page either: it moves on with its first row, however much
  more that row wraps on paper than on screen. _(desktop)_
  → `src/features/editor/desktop/printKeeps.ts`, `desktopPrint.css`,
  `tests/desktop-pdf-export-stories.mjs`
- The PDF's text is selectable and searchable, and its document title is the note's title.
  An empty note prints one page holding its title. _(desktop)_
  → `tests/desktop-pdf-export-stories.mjs`
- A link or web address that opens outside the app is a clickable link in the PDF to its
  address; note links and wikilinks print as text. A link that wraps is clickable on every
  line and page it is printed on. _(desktop)_
  → `src/features/editor/desktop/lineSegments.ts` `createSegment`,
  `tests/desktop-pdf-export-stories.mjs`
  > **Gap:** on macOS, WebKit writes one clickable rectangle over every line a wrapped link
  > touches, so words printed beside it on those lines open it too, and a link printed after
  > it on its last line can sit inside its rectangle. _(macOS)_
- On Linux, where WebKitGTK writes a PDF with no links, the export finds each link's printed
  text in the PDF and adds its link there, appended to the file without changing how any page
  looks. A link it cannot find where it is printed stays plain text: it is never linked
  elsewhere, and the export still succeeds. A link alone on its line is found only on a
  printed line of its own, never in a sentence holding the same words. A link printed again
  unlinked with the same text beside it (two identical lines, one linked) stays plain text
  too: nothing tells which is the link. A WebKitGTK that writes links itself gets none
  added. _(desktop)_
  → `apps/tauri/src-tauri/src/pdf_export/link_annotations.rs`
