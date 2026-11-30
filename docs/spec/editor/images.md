## Images

Web rendering details here describe desktop. Native
mobile behavior is specified in [mobile images](mobile/images.md).

- Pasting an image into the editor (desktop) saves it to the notes directory
  and inserts `![](filename)`; supported types follow
  `@futo-notes/editor` `IMAGE_EXTENSIONS`, conformance-locked to the canonical
  Rust vault rule. Native Swift/Kotlin pickers receive that Rust list through
  generated UniFFI bindings. Both clipboard shapes work: a raw
  bitmap (OS screenshot-to-clipboard) and a browser **Copy Image** (which the
  source app puts on the clipboard as an `<img>` `text/html` fragment plus a
  bitmap). When the paste event exposes an image file its bytes are saved by
  `fs_save_image`; otherwise the bitmap is read from the OS clipboard via the
  `fs_paste_clipboard_image` Tauri command. This native fallback is required on
  Linux/Wayland, where WebKitGTK hides the clipboard image from the JS paste
  event — a screenshot arrives with empty `items`, and a Copy Image arrives as
  a lone `text/html` item — so the gate is "no image file found and no
  `text/plain` to paste" (plain/rich-text pastes are left untouched).
  Verified on Linux (WebKitGTK) and Windows (WebView2), both image types,
  2026-06-22. → imagePaste.ts `handlePasteEvent` / `looksLikeImagePaste` /
  `pasteFromNativeClipboard`;
  `apps/tauri/src-tauri/src/image_commands.rs` `fs_save_image` /
  `fs_paste_clipboard_image`
- **Which file a note's image loads is one rule, the same on every platform**
  (`futo_notes_image::vault_image_path`; desktop through `fs_image_path` /
  `fs_read_image`, iOS and Android through UniFFI). A destination that is not a
  remote `http(s)` address is read from the vault root, never the note's folder:
  - percent-decoded as a URL path is — `%` and two ASCII hex digits is one byte, so
    `my%20photo.png` loads `my photo.png` and `photo%2Epng` loads `photo.png`;
  - a reference with any other `%` (`100%.png`), or whose decoded bytes are not
    UTF-8 (`bad%FF.png`), is taken literally, undecoded;
  - `.` and empty segments are dropped and `..` steps back one folder; one that
    steps above the vault root, is absolute, holds a `\` or a NUL, or is not an
    image filename loads nothing;
  - a `:` is an ordinary character (`12:30.png`), except on Windows, whose
    filesystem boundary refuses it (`C:` is a drive there, `name:stream` a data
    stream);
  - only a regular file inside the vault loads: never through a symlink or
    junction, never a folder, pipe or device;
  - whether a destination is a vault image is decided by this rule at load time,
    never by the engine's per-keystroke classification of the undecoded spelling.
    Hand-reviewed goldens every shell is held to:
    `tests/conformance/vault-image-references.json`. → crates/futo-notes-image/src/lib.rs,
    crates/futo-notes-core/src/files/vault_fs.rs `open_regular_file`,
    apps/tauri/src-tauri/src/image_commands.rs, crates/futo-notes-ffi/src/notes/rules.rs
- Images render inline via the Tauri asset protocol, falling back, per file, to the
  bytes Rust reads from the file it checked (`fs_read_image`) as a `blob:` URL, which
  the shipped CSP admits. The fallback serves a vault outside the asset protocol's
  scope (a Windows network share, a Linux folder outside `$HOME` or under a dot
  folder) and a webview that answers the asset request but paints a blank box (macOS
  WKWebView, some WebKitGTK); the gate is a real image-decode probe, not a HEAD probe,
  and is made for each file, so one vault can use both.
  → `src/lib/platform/tauri/images.ts` `vaultImageUrl` / `canDecodeImageUrl`,
  apps/tauri/src-tauri/tauri.conf.json `img-src`. _(Tauri)_
- Inline image rendering depends on the referenced file existing in the vault.
  That file is delivered across devices by sync — the image binary syncs
  alongside its note, so `![](image-…)` resolves on every device, not just the
  one that created it. → [sync.md](../sync.md) "Embedded images sync with their
  notes"
- A vault image's `<img src>` is resolved for display only; the note's own text — what
  gets saved — stays the bare vault reference. Opening a note with an image therefore leaves
  the file byte-identical, and an edit elsewhere in the note still writes `![](image-…ext)`,
  never the shell's `asset://` URL. → src/features/editor/desktop/pictureLoading.ts,
  features/images/vaultImageSrc.ts, tests/desktop-editor-image-stories.mjs
- A vault image whose URL cannot be resolved yet renders as nothing rather than
  a broken-image glyph, and resolves itself as soon as the URL arrives — a per-file
  resolution is asynchronous and is not accompanied by a document change.
  → src/features/editor/desktop/pictureLoading.ts, features/images/vaultImageSrc.ts
  `onVaultImageSrcChange`
- Tauri desktop resolves each file through
  `PlatformFS.getImageReferenceUrl`, which the editor installs at mount as the per-file resolver. The
  editor asks per image RENDERED rather than scanning the document, so a large note only
  pays for the images someone looks at (M5). A file that will not resolve — it has not
  synced in yet — is retried by a later render rather than remembered as failed.
  _(desktop)_ → features/images/vaultImageUrlResolver.ts, features/images/
  vaultImageSrc.ts `requestVaultImageUrl`
- **Desktop has three ways to add an image, and all three end in the same
  place**: the bytes land in the vault root under a generated space-free name
  and `![](image-…ext)` goes into the note at the caret. _(desktop)_
  1. **Paste** — the clipboard path above.
  2. **`/image`** — the `/` block menu's Image item opens the OS file picker
     (`PlatformFS.pickImages`), copies the chosen file into the vault
     (`saveImagePath` → `fs_save_image`) and inserts the reference. The typed `/image` run is
     deleted immediately and the reference lands whenever the file is chosen.
     The item is offered on every host the menu is (desktop only); where there
     is no picker it is inert rather than hidden, and inserts nothing.
  3. **Drag and drop** — dropping image files from the OS onto the editor
     inserts them at the drop point, or at the caret when the point resolves to
     no text position. Several images at once are inserted in the order dropped,
     and one that fails to save does not abort the rest.
     → src/features/editor/imageInsert.ts, desktop/slashItems.ts,
     src/lib/platform/tauri/images.ts `pickImages`, tests/desktop-editor-paste-stories.mjs,
     tests/desktop-editor-slash-stories.mjs
- **A file drop reaches the app as an ordinary HTML5 `drop`, but the SHAPE it
  carries is engine-dependent.** The desktop window config sets
  `dragDropEnabled: false` on every platform (Linux too since QA #017),
  which stops wry installing a native drop target, so the drop arrives in the
  page and the editor reads it directly. Linux used to
  leave the flag at its default, reasoning that the same native layer was
  needed to leave the sidebar's internal drags alone; that GTK relay's own
  external file-URI handling turned out to never fire the `drag-drop` signal
  at all on a native-Wayland compositor (confirmed Hyprland/wlroots — matches
  upstream tauri-apps/tauri#11282, tauri-apps/wry#1256), so a file dragged in
  from a file manager silently did nothing in a packaged build — invisible
  from `just tauri-dev`, which has always forced the flag off. Chromium
  (macOS/Windows) populates `dataTransfer.files` with the bytes already read.
  WebKitGTK (Linux) does NOT populate `files` for an OS file drop at all, and
  a real capture off a packaged Fedora/Hyprland build (2026-09-15) showed its
  payload is NOT where RFC 2483 says it should be either: WebKitGTK
  ADVERTISES `text/uri-list` in `dataTransfer.types`, but `getData` on it
  always returns an empty string — the dropped path lives only in the
  sibling `text/html` flavor, as an `<a>` element whose TEXT CONTENT is the
  `file://` URI, with no `href` attribute at all. Internal sidebar/tab
  dragging is untouched either way (pure in-page HTML5 DnD that wry's signal
  handlers never intercepted, and never advertises `text/uri-list`). Tauri's
  own drag-drop event (`PlatformFS.onFileDrop`, paths only, no bytes) stays
  wired as a defensive fallback for a distro/compositor combination that
  still runs wry's native layer, but nothing is currently expected to deliver
  that shape.
  _(desktop)_ → apps/tauri/src-tauri/tauri.conf.json,
  src/lib/platform/tauri/fileDrop.ts,
  src/lib/platform/dragDropConfig.test.ts,
  src/features/editor/imageInsert.ts `filePathsFromDrop`,
  src/features/editor/desktop/imageInput.ts `drop`

- **A drop carrying files, or one advertising `text/uri-list` with none, is
  always claimed, image or not.** The browser's default for an unclaimed file
  drop is to navigate the webview to that file, which would tear the running
  app down mid-edit — so a dropped `.md`, PDF or archive is swallowed and
  ignored rather than inserted, and never becomes an `![](…)`. A drop
  carrying neither shape is left entirely alone, so an in-page drag is
  unaffected. _(desktop)_
  → src/features/editor/imageInsert.ts `dropCarriesFiles` / `imageFilesIn` /
  `filePathsFromDrop` / `imagePathsIn`, tests/desktop-editor-paste-stories.mjs
- Which dropped or picked files count as images is `isImageFilename` — the same
  `IMAGE_EXTENSIONS` list paste uses, conformance-locked to the canonical Rust
  vault rule, never a second list. A file's own extension decides the name it is
  stored under, falling back to its MIME type when it carries no image
  extension. → packages/editor/src/images.ts,
  src/features/editor/imageInsert.ts `imageExtensionFor`

  Verified on the real Linux desktop app (Fedora 44, WebKitGTK, dev build,
  2026-09-03): a pasted PNG landed in the vault as a valid 1×1 PNG with
  `![](image-…png)` in the note; the `/` menu offered 12 items and `/image`
  filtered to Image; `fs_save_image` copied a real path in and refused a `.md`
  at the Rust layer; and a `tauri://drag-drop` carrying an image path inserted
  it at the drop point, while the same event carrying a `.md`, or carrying an
  image dropped outside the editor's box, left the note untouched. Not yet
  exercised by a genuine human OS drag on any platform, nor the native file
  chooser opening (`dialog:allow-open` is granted and the command reaches
  argument parsing, so the permission half is proven).

- Clipboard image paste is claimed by the desktop editor's paste handler and captured
  through the sink for the host it is running in (`PlatformFS` on Tauri desktop).
  `classifyImagePaste` decides which pastes count as an image, and a claimed image paste
  never also lands as pasted content. A paste carrying plain text is left to the editor. →
  src/features/editor/imagePasteSink.ts, imagePaste.ts `classifyImagePaste`,
  desktop/imageInput.ts `paste`, tests/desktop-editor-paste-stories.mjs
- An image destination containing a space needs its CommonMark spelling
  (`![](<my photo.png>)`); the bare `![](my photo.png)`
  is not an image in CommonMark and renders as text. Every filename the app
  itself generates is space-free, so this only reaches notes written elsewhere.
  → `image_commands::write_image`

- **A delayed image completion belongs to the note it was started on** — the
  same rule as the native attachment generation below, stated once for the
  desktop editor, which is a SINGLE component reused across every note. Drop,
  `/image` pick and clipboard paste each claim the live document BEFORE their
  first `await`; one claim covers a whole multi-image batch. When the editor
  has adopted another note (or been torn down) by the time the bytes land,
  nothing is inserted anywhere — never into the note now on screen — and the
  image file that insertion just created is deleted from the vault, so an
  abandoned drop leaves no blob nothing points at. Equal text in the two notes
  does not preserve the outgoing note's claim. Silent: there is no
  message, because the note the user is looking at is correct and untouched.
  _(desktop)_ → src/features/editor/imageInsertTarget.ts, imageInsert.ts,
  imagePasteSink.ts, desktop/imageClaimTarget.ts, imageInsertTarget.test.ts
- The Android text-first camera flow checkpoints accepted edits before launching and persists only the pending capture UUID, originating note ID, vault root and output URI through Activity/process recreation; after bootstrap it reopens that same existing note and acquires a fresh session claim before accepting more input. A missing note or changed vault abandons the result; no draft body is recovered. _(Android text-first editor)_ → `ImagePicker.kt`, `MainActivityShell.kt`, `textfirst/TextFirstImages.kt`, `CameraRecreationTest`
- _(Android text-first editor, dev builds only)_ Committing image content from a keyboard (`InputConnection.commitContent`) saves it through the same gated attachment workflow as a pasted image ([mobile/images.md](mobile/images.md)): the originating session is claimed when the content arrives and the insertion is acknowledged before it can be abandoned, so the image lands in the note it came from. A closed session refuses image content without writing a file. Inside a table cell, image content is refused (cells carry one line of inline text) and no file is written. Verified live (clipboard paste, reopen) on the emulator 2026-11-03; real Gboard image insertion was not exercised, only the `commitContent` seam. → `TextFirstImageContentTest`, `textfirst/TextFirstClipboard.kt`, `TextFirstImages.kt`; evidence `spec-318-artifacts/331/` (`live-clipboard-paste.png`, `live-reopen.png`, `final2-TextFirstImageContentTest.xml`)
- #326 outcome (emulator, 2026-11-03): the camera photo drawn behind un-displaced text was not reproduced; a 640x360 PNG reopened and natively inserted lays out with the following text below it, and the one defect found (a layout-order crash on insertion, from watcher priority) is fixed. The real camera shutter could not be driven, so a photo taken on a physical device remains unobserved. _(Android text-first editor)_ → `TextFirstImageAttachmentTest`
