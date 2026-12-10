## Where the other verbs live

`actions` is authoritative but answers only for the screen you are on; this says what to open.

- **Phones rename a note from its title field** (`SetTitle` in the editor); a note row has no rename.
- **Android's find, move, copy-path and delete for the open note** are in the ⋯ menu:
  `ToggleNoteActionsMenu` first.
- **Menus iOS presents itself** (a row's long-press menu, swipe actions, the editor's ⋯ menu, the
  sort menu) have no verb: `tap {"ref":…,"hold":0.8}` or `tap` the ⋯ / Sort by, then `tap` the
  item `elements` lists. What the item opens has verbs again.
- **Desktop tabs**: `ActivateTab` / `CloseTabAt` / `MoveTab` indexes count from **0**;
  `ActivateTabByNumber` is the Cmd+1..9 key, 1-based, 9 = last.
- **Own-server sync fields** (`ConnectSync`, `SyncNow`, `DisconnectSync`) exist only after
  `ToggleOwnServer`. A debug build signs in to the test stack with `DebugSignIn {sub}`, no browser.
- **A verb whose control asks first** opens the app's own dialog and stops; `{"answer":"confirm"}`
  or `"dismiss"` answers it in the same call. What arrives from outside the app is an argument: a
  file picker's `path`, the camera's `code` (`ScanPairingCode`).
- **A page opens for real** (Buy, Subscribe, Log in): a macOS debug build puts it in Safari behind
  your window. Sign-in and checkout then wait on it, the desktop receipt still running, a phone's
  answering `started`; `CancelWaitingForBrowser` ends the wait.
