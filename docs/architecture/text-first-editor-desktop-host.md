# Text-first editor: desktop host commands

Appendix to [the renderer handoff](text-first-editor-host.md). The Tauri side of the
portable transport: `apps/tauri/src-tauri/src/editor_host.rs` (commands and state) and
`editor_host/worker.rs` (the per-note worker), typed client
`src/lib/platform/tauri/editorHost.ts`. The renderer is `src/features/editor/desktop/`: its
view draws the engine's display text, and `attachedNote.ts` holds the open note's attachment.

Commands (`editor_switch`, `editor_reload`, `editor_request`, `editor_checkpoint`, `editor_rename`,
`editor_close`, `editor_note_ids`, event `editor:saved`) are defined in `editor_host.rs`; each
outcome is an `EditorOutcome`. A failed switch leaves the previous note attached. A page never names
a rename destination: `editor_rename` runs `save_draft_as` in one Store workflow. `editor_request`
never gates typing on its ack. `editor_hold_saves` is test-only.

- **Threading.** One worker thread per attached note owns the `StoreEditorHost`; it opens,
  answers requests in arrival order, checkpoints and renames. Commands only queue and wait,
  so no Store I/O runs on the IPC or UI threads. One note is attached per app (all windows).
  `editorHost.ts` sends every command one at a time, in the order the page sent it, so
  requests reach the worker in sequence order and a checkpoint writes every edit sent before
  it; the page itself never waits on a reply to keep typing. Commands that save go through
  `invokeVaultCommand`, so a vault that stops accepting writes raises the vault-unavailable
  state; `editor_request` does not (a stale token is a page race).
- **One owner of which note is attached.** Every outcome names the note the attachment holds
  and carries a `stamp`: 1, 2, … per token, in the worker's order. Tauri does not order events
  against command replies, so the page applies each outcome once, in stamp order, an earlier
  one in flight holding a later one back, and a command settles once its outcome is applied
  (`attachedNote.ts` `arrive`). One `editor:saved` listener, registered before the first
  command, routes by token: an event that beats its note's opening reply waits for it, and a
  released note keeps listening until its last outcome is applied. A store workflow that
  moves the attached note — `local_notes_move`, a folder rename or move, a sync relocation, a
  rename the file watcher saw — moves the attachment in the same span (the Store's
  `IdentityTransition`; for sync, `futo_notes_core::files::note_moved` while it holds the
  vault guard; for the watcher, `LocalNoteStore::observe_external_change` under the gate and
  the guard, once the old file is gone or holds only the attachment's own recreation of it,
  with the renamed file holding what it held before) and
  wakes the worker, which reports it on `editor:saved`. The page's own
  `savedSource` (what the note held when the draft last matched it) advances only from an
  outcome with `saved` whose `revision` is the engine's current one.
- **Save policy.** Saving is the worker's job, never a page request. After each job the
  worker re-arms `save_delay()` (500 ms after the last edit, at most 2 s after the first
  unsaved edit); when it elapses the worker runs `save_if_due()` and emits `editor:saved`
  so the page can apply the save's mutation. A failed save does not pause input and
  retries 2 s later; the page shows one save-failure toast per streak of failures, until a
  save lands. The page's own `editor_checkpoint` is an explicit save-now.
- **Closing.** `editor_close`, a switch to another note and app exit save before dropping the
  worker; with `discard` (the vault refuses writes) they drop the draft instead. A process
  crash loses at most the unsaved window; there is no recovery log. A vault reset
  (`local_notes_reset`) is the exception: the Store ends the attachment under the reset's own
  gate hold, discarding its draft, and only then is the worker dropped, so nothing is written
  back into the emptied vault.
- **Coexistence.** `local_notes_save` refuses the attached note (the Store's `save_unattached`
  checks the editor lease by collision key, its current id after renames, under the same
  gate hold as the write, so an attach cannot slip between).
  A create (`local_notes_save` with no original id) is not refused, even for the attached
  note's name: it installs a fresh file under a free name (`flush.rs` `save_unattached`).
  The plain `save`/`flush_draft` do not check: an old save would overwrite the note and the
  editor's next save would then park its draft as a conflict. The page saves the attached
  note only through the editor's own saves (`editor:saved`, `editor_checkpoint`,
  `editor_rename`, `editor_reload`, `editor_close`, `editor_switch`). A title rename is
  `editor_rename`, never a checkpoint followed by `local_notes_move`. A deleted note answers
  every later request with an error, so close it.
- **Note ids.** The open snapshot carries them (`snapshot.note_ids`, from the one vault walk
  that opens the note), so the first projection resolves every wikilink. Call
  `editor_note_ids()` after the page's own note mutations and on `fs:change`, and pass the
  result to `update_note_ids`
  (the page's `update_note_ids` never changes its source, selection or history).
