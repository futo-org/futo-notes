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
  Paste are verbs. A sent drag fires no `dragover`, `drop` or `dragend`, so nothing reorders and
  the page stays mid-drag: move a tab with `MoveTab`, a note or folder with `MoveNote`/`MoveFolder`.
- **On macOS a key never reaches the menu bar**, so a chord that is only a menu item's key
  equivalent does nothing (`press Mod-a` selects nothing): use `do SelectAll`, `Copy`, `Cut`, `Paste`.
- **iOS `type` can leave Shift latched after a capital, `?` or `!`**, for every later key in every
  field (`"Hi "` lands as `HI `, `8` as `*`). On a simulator that took a key press since boot and
  was claimed again, every shifted key latches it and `press Shift` does not release it; `relaunch`
  helps until the next shifted key, and `just qa-claim ios --reboot`, then `relaunch`, ends it. The
  keyboard also autocapitalizes a sentence's first letter. Read `doc` back after typing.
- **iOS `press` has one chord, `Shift-Tab`**, and refuses a tap `count`: `axe` re-probes before every
  touch, so two touches are two taps; select a word with `do Select`. Android `press` takes chords
  (`Mod-z`, `Shift-Tab`; API 33+) and `tap {"x","y","count":2}` (or 3) is a real double tap.
- **Android shows no words to aim at.** `doc` lists on-screen lines only; `show {"text"}`, `at`,
  `events` and `diff` are refused 409. `tap {"text"}` matches `elements` rows by the text they
  show: a body up to 40 characters whole, a longer one cut to 39 plus `…`, and a word the row shows
  aims at the field's middle. To hit a word, tap `x`,`y` in dp: scale a screenshot point by the
  `elements` width over the image width.
- **Android `press Back` at the root leaves the app**: `state` then says `screen "none"` and
  everything refuses until the app is launched again.
- **`pending` is the moment the receipt closed.** Saves are debounced, so an edit's own receipt
  can show nothing unsaved; the file on disk (`file`) is the oracle for what landed.
- Any refusal exits 2 and stops the rest of a batch; a malformed command exits 1 without reaching
  the app.
- `do` from raw `curl` skips target vetting and the trace file. Use the CLI.
