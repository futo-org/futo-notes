# Native mobile text-first editor

Behaviors of the native text-first editor that iOS and Android share: the engine
(portable-core) rendered by native views, as opposed to the desktop WYSIWYG
editor. Lines here are *(mobile)*: true on iOS and Android alike.

- A line moves here from an *(Android text-first editor)* tag in the same commit
  that makes it pass on iOS. Until then it keeps its *(Android)* tag.
- A line that is truly platform-specific (a keyboard, gesture or OS service one
  platform has and the other lacks) keeps its *(iOS)* or *(Android)* tag.
- Engine behavior independent of any renderer belongs in
  [portable-core](portable-core.md), not here.

- *(mobile)* Debug and Release open notes in native Linedown views; editor availability is independent of the Debug identity and notes-root guards. → apps/ios/Sources/Notes/List/NoteListView.swift, apps/android/app/src/main/java/com/futo/notes/MainActivityShell.kt
- *(iOS)* The active note or table cell finishes its own marked text exactly once, including on checkpoint and when UIKit unmarks without reporting a text change. → apps/ios/Sources/Editor/TextFirst/TextFirstEditorController+Input.swift, apps/ios/Sources/Editor/TextFirst/TextFirstCellEditor.swift, apps/ios/Tests/Editor/TextFirst/TextFirstCaretOwnershipTests.swift
- *(mobile)* The engine's selection is the editor's one selection on Android and iOS. Hosts show and report Rust's selection, send native selection changes to the engine, and never compute a caret; after a call returning no change (`None`), they adopt the session's selection through `current_selection`. Only an input method's composition leads, until it ends; its native selection changes go to Rust in provisional coordinates and Rust maps the stored selection when committing. → crates/futo-notes-ffi/src/editor/current_selection.rs, apps/android/app/src/main/java/com/futo/notes/textfirst/EditorEngineSelection.kt, apps/android/app/src/main/java/com/futo/notes/textfirst/EditorEngineVerification.kt, apps/ios/Sources/Editor/TextFirst/TextFirstEditorController+Input.swift

The section files under `mobile/` are added as lines move.

- [Clipboard and system text actions](mobile/clipboard.md)
- [Toolbar state and commands](mobile/toolbar.md)
- [Heading keys](mobile/headings.md)
- [Lists, checkboxes and links](mobile/lists.md)
- [Images](mobile/images.md)
- [Tables](mobile/tables.md)
- [Code block header fields](mobile/code-blocks.md)
- [Block drag](mobile/block-drag.md)
- [Find in note](mobile/find.md)
- [Long notes](mobile/long-notes.md)
