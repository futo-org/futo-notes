# Where the app lies to you

- **Overlays do not change `screen`.** Settings, search, menus, dialogs and the find bar add
  their verbs while open (and modal ones hide every verb behind them); know a surface is open from
  `state` or `actions`, not `screen`.
- **A vanished sidebar row is not a deletion.** The tree draws nothing inside a collapsed folder;
  confirm a move, rename or delete with `notes`, the vault itself.
- **A new note is `Untitled` until `SetTitle`.** Typing never renames it.
- **Desktop formatting verbs exist only while text is selected** (`Bold`, `Heading2`, `Quote`:
  the selection toolbar's buttons): `Select` first. A list, a code block or Indent is a `press`.
- **Convenience verbs are not input a person produces.** `actions` marks them (`ScrollToRow`,
  `ScrollBy`, `ScrollToLine`, `Insert`, `Replace`): use them to get somewhere. When the behaviour
  is about scrolling or typing itself, use real `scroll` (desktop) or `drag` (phone), `type`, `press`.
- **A rect's `x,y` is its corner**, which is padding: a click there reports `no change`. Aim by
  `ref` or `text`.
- **Desktop real input never activates the window**, so `state.editor.focused` and
  `document.hasFocus()` stay false while the human is elsewhere; DOM focus still moves.
- **Desktop `drag` cannot exercise text drag-and-drop**, and a right-click where the app has no
  menu never opens the web view's native text menu (either would wedge the window). Copy, Cut and
  Paste are verbs.
- **iOS `type` can leave Shift held after a capital** (pc_7e2c60a86250), and the keyboard
  autocapitalizes a sentence's first letter. Read `doc` back after typing.
- **Android `press Back` at the root leaves the app**: `state` then says `screen "none"` and
  everything refuses until the app is launched again.
- **`pending` is the moment the receipt closed.** Saves are debounced, so an edit's own receipt
  can show nothing unsaved; the file on disk (`file`) is the oracle for what landed.
- Any refusal exits 2 and stops the rest of a batch; a malformed command exits 1 without reaching
  the app.
- `do` from raw `curl` skips target vetting and the trace file. Use the CLI.
