# Tabs — Spec _(desktop)_

Multi-tab is a desktop-Tauri surface; the mobile Tauri shell and the native
shells are single-document. → TabsStrip.svelte, tabsStore.svelte.ts

## Tabs

- Multiple notes can be open in tabs; the strip shows each note's title
  (truncated with ellipsis). Clicking a tab activates it.
- A "+" button (or Ctrl/Cmd+T) opens a new Home tab; a tab with no note shows
  the For You home and can be reused.
- Middle-click or Ctrl/Cmd+W closes a tab; Ctrl/Cmd+Shift+T reopens the last
  closed tab.
- Tabs drag to reorder.
- A hairline separates the top band from the editor beneath it; the active tab
  breaks it and shares the editor's background, so the tab reads as the top of
  the page rather than a floating card. Where the sidebar is beneath the band
  instead, there is no hairline. → tabsStrip.css, desktop-shell.css
- Open tabs, their order, per-tab scroll position, and the active tab persist
  across restarts in `.app-config.json`; saves merge the `openTabs` snapshot
  without discarding sidebar layout fields. →
  `src/lib/platform/tauri/appConfig.ts`, `startTabsPersistence.ts`
- If notes failed to load at startup, tab hydration still completes (so routing
  and tab transitions work) but skips validating persisted ids against the
  empty cache and installs no persister — a transient bootstrap failure never
  prunes or overwrites the saved tab layout (#33). → `startTabsPersistence.ts`
- A new tab (background or foreground) inserts immediately after the active
  tab, not at the end of the strip; opening the unsaved "new" note twice
  reuses the existing unsaved tab. → tabsStore.svelte.ts `openNote`
- The window URL hash mirrors the active tab (`#/note/<id>`, `#/note/new`);
  navigating the hash (webview back/forward, deep link) opens that note in the
  current tab. Hash routing waits for tab hydration. → app/router.ts, App.svelte
- Opening a note from the sidebar replaces the current tab's note.
  Ctrl/Cmd+click, Shift+click, or middle-click opens it in a new **background**
  tab (the current tab stays active); Ctrl/Cmd+Shift+click opens it in a new
  **foreground** tab. → tabsStore.svelte.ts `modeFromEvent`
  (regression-locked by tabsStore.test.ts)
- The tab, the title and the editor always name the same note: a tab sent back to the note
  it is leaving while the next one still opens opens that note again, and an untouched new
  note returned to that way is kept. → app/createTabNoteTransition.ts `switchTo`,
  features/notes/noteSession.svelte.ts `openLeavingUntouched`,
  createTabNoteTransition.test.ts, noteSessionLoad.test.ts

## Keyboard shortcuts

- Ctrl/Cmd+P — search popup; Ctrl/Cmd+N — new note. _(also mobile-keyboard
  capable platforms)_ → NotesShell.svelte
- Ctrl/Cmd+F — find in the open note; Ctrl/Cmd+G / Ctrl/Cmd+Shift+G — step to
  the next/previous match while the find bar is open, from anywhere in the
  window (behavior owned by [editor.md](editor.md) "Find in note"; contrast
  Ctrl/Cmd+P, which searches across notes). A focused surface that claims the
  chord first keeps it; in particular, Ctrl/Cmd+F does not open note-find
  behind the cross-note search popup. → registerNotesShellShortcuts.ts,
  SearchPopup.svelte
- Ctrl+Tab / Ctrl+Shift+Tab — next/previous tab (Ctrl+PageDown / Ctrl+PageUp
  as fallback; Cmd+Alt+Right/Left on macOS).
- Ctrl/Cmd+1…9 — jump to tab N; 9 always jumps to the last tab. _(Linux)_ Alt+1…9
  does the same, as Firefox and Chrome bind it there.
- On a layout whose digit row needs Shift (French AZERTY), those tab chords
  count the digit key by its place, as browsers do; an AltGr chord on that key
  still types its character (# { [). → registerNotesShellShortcuts.ts
- Editor: Ctrl/Cmd+B bold, Ctrl/Cmd+I italic, Ctrl/Cmd+E inline code,
  Ctrl/Cmd+Alt+X strikethrough, Ctrl/Cmd+Z / Ctrl/Cmd+Shift+Z undo/redo,
  Tab/Shift+Tab and Ctrl/Cmd+] / Ctrl/Cmd+[ indent/dedent, Ctrl/Cmd+Alt+1…6 headings and Ctrl/Cmd+Alt+0 body
  text. These come from the editor's own keys, not from app chrome. →
  src/features/editor/desktop/keys.ts (desktop: editor/desktop/editing.md);
  crates/futo-notes-editor (mobile)
