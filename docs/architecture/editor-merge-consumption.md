# Consuming shared editor merges

Rules for hosts of the shared editor. `futo-notes-merge` owns the merge (line merge, then a
word-token retry); ADR-0012 states the exact bounds. Competing edits of one word, same-position
insertions and delete/edit overlap preserve both versions.

- `LocalNoteStore::flush_draft_merged` returns `MergedDraftResult { source, flush }`. Opt in only
  when the consumer can adopt the returned `source` as its saved baseline with history and
  selection intact, and applies the complete mutation. Legacy `flush_draft` stays for older
  renderers so they cannot save merged disk bytes against a different baseline.
- Never pair `flush_draft_merged` with an attached host: the host's saved baseline goes stale.
- `StoreEditorSession` (native) adopts clean merges itself. Drain `take_coordinated_changes()` after
  checkpoint/save-if-due on errors as well as success: outside divergence can settle a composition
  before persistence fails. A write failure does not apply the prepared adoption.
- The portable page owns selection, history and composition, so the worker cannot adopt for it.
  `checkpoint()`/`save_if_due()` return `PortableSave { flush, offered }`. The saved baseline stays
  the draft; a draft typed past an unadopted offer merges again at its next save instead of
  overwriting the outside change. The page adopts with `adopt_merged_source(expected, source)`,
  then sends the returned Append in sequence. A refused adoption (stale revision, composition,
  front matter, history bounds, ambiguity) changes nothing; reopen the note, the file holds both sides.
- Sync renames: sync moves an attached draft with its file in the same vault-guard hold
  (`futo_notes_core::files::note_moved`). Deliver sync's explicit rename pairs (collision-resolved
  final ids included) to `refresh_external_changes` after sync commits files. A shell that can
  save between the sync cycle and its projection calls `follow_sync_renames` first, as desktop does.
  Never derive a rename from similar filenames or from updated/deleted id lists.
- After a rename the draft keeps its source, selection, composition and history; its saved baseline
  stays the pre-rename source, so the next save merges against disk at the final id (or parks).
  Use the session's current id after every save, including conflict parking.

Shared contract tests do not prove a keyboard's visual marked-text behavior; that stays a
device verification.
