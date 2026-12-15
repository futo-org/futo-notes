### Sync state and vault identity

- The persisted sync state (`.e2ee-state.json`) is tagged with the server
  collection it describes; connecting to a **different** collection (vault
  reset, account recreation, server wipe) resets the cursor + object map and
  re-reconciles from scratch. Without this, the stale `max_version` can sit
  beyond the new collection's head and every pull silently comes back empty —
  the client never sees remote changes again (observed 2026-06-04 on all three
  clients). Untagged pre-existing `.e2ee-state.json` files are UNKNOWN
  provenance and reset the same way — trusting them once (the
  original behavior) re-persisted a possibly-stale cursor tagged with the new
  collection, permanently burying the corruption for exactly the cohort the
  tag was meant to heal; a stale object map is equally bad on the push side
  (entries claiming the server holds a note make the push skip it). The reset
  costs one bootstrap pull from cursor 0, which hash-dedups
  against local files. → futo-notes-sync `checkpoint.rs`
- **A running session uses its in-memory sync state only against the checkpoint
  it last loaded or saved.** The object map in memory is a copy of the folder's
  `.e2ee-state.json`, and a push reads "mapped but absent locally" as a local
  delete — true only of the folder that map describes. The session keeps a
  SHA-256 of the checkpoint bytes it last loaded or wrote, and compares the
  folder's file before every cycle (in the session and again as the cycle
  starts), between its steps (bootstrap, push, pull, late push: a swapped
  folder ends the cycle with what it did so far), before every remote delete,
  and inside every checkpoint save. Progress no checkpoint holds (a save of it
  failed) is dropped after the cycle, as a relaunch would (see
  push-first-and-checkpoints.md). A folder holding a different file or none — deleted and
  recreated empty, restored from a backup, or with only `.e2ee-state.json`
  removed — gets what a relaunch gets: the session drops its memory and loads
  the folder's own checkpoint, or bootstraps when there is none. Credentials and
  live sync stay; nobody is signed out; the reload is silent apart from one
  `sync_checkpoint_reloaded` journal record. A save never overwrites a
  checkpoint it did not load or write, so a restored folder keeps its own restart
  point; bytes it or a failed pull installed whose directory fsync failed are
  still its own. The
  session compares the folder again after every cycle, whatever the outcome,
  because a swap mid-cycle surfaces as whatever step met it first (often only
  a refused save in the summary): a changed folder reruns the cycle once after
  reloading, silently, and the result still lists the notes the first attempt
  changed and its counts (its failures are the rerun's); a second swap in a row fails with "Your notes folder
  changed while syncing. Sync again." (an I/O error). A folder that is gone, or
  whose checkpoint cannot be read, keeps the in-memory state the cycle started
  from (its last saved checkpoint), since it may come back intact, but no cycle
  runs on it. An account or server error the cycle met still stands; a gone folder fails as missing, before
  or after the cycle, and an unreadable checkpoint as an I/O error. The accepted cost: a checkpoint deleted on its
  own makes the bootstrap compare every note with the server, so a note edited
  but not yet pushed can come back as a conflict copy. Known limit: the checks
  run at those points, not on every file operation, so a swap landing inside a
  step is not caught there — between a save's check and its write the old map
  can land in the new folder; a restore during uploads can send the backup's
  older text; a folder swapped out and back during the scan can have notes
  deleted on the server that the next cycle re-uploads as new notes. A pull's
  batch save never maps a note it wrote that the folder no longer holds. A
  backup copied while a sync ran can hold a checkpoint newer than its notes;
  restored, it reads the notes it lacks as deletes, as a relaunch on it
  would. These all stem from reading a mapped note's absence as a delete;
  closing them is left to a sync redesign with per-note history and
  recoverable deletes, not more checks. Before this, the
  in-memory map outlived its folder: an emptied or restored vault had every
  note it lacked deleted from the server and every device, while a relaunch on
  the same folder was safe. → futo-notes-sync `checkpoint.rs`
  (`CheckpointFingerprint`, `compare_with_folder`, `save`), `session/cycle.rs`,
  `session/connect.rs` (`adopt_folder_checkpoint`), `sync/push/delete_local.rs`;
  guarded by `session/cycle/tests/replaced_vault.rs`,
  `a_vault_folder_swapped_before_the_scan_stops_before_remote_deletion`,
  `save_writes_only_over_the_checkpoint_it_last_loaded_or_saved` and
  `a_save_installed_without_its_directory_sync_still_owns_the_checkpoint`
- The one-time legacy import of a pre-port `.app-state.json` object map is
  TAGGED with the vault's `e2eeCollectionId` (written next to the map in the
  same file), so reconnecting to that same collection KEEPS the imported map
  instead of resetting it — a note edited offline before the port lands as a
  clean update to its existing object (same object_id, PUT at the next
  version) rather than a conflict copy or a re-POSTed duplicate. A kept import
  is written as `.e2ee-state.json` as soon as it loads, so an emptied folder
  reads as a swap from the first cycle; one that cannot be written, or that
  sits beside an unreadable `.e2ee-state.json`, is dropped like an untagged one.
  Only connecting or relaunching imports it: a folder swapped in mid-session is
  not one being upgraded, so its `.app-state.json` is ignored. Importing
  then connecting to a _different_ collection still resets, and an older
  pre-port file that predates `e2eeCollectionId` carries no tag and resets as
  UNKNOWN provenance (the bootstrap pull from cursor 0 then hash-dedups). →
  futo-notes-sync `checkpoint.rs`; guarded by
  `a_loaded_legacy_map_is_written_as_a_checkpoint_so_an_emptied_folder_reads_as_a_swap`
- **Clients use one canonical vault (collection) per account even though the
  server preserves plural collection rows.** The server must retain every
  pre-existing collection during upgrades — deleting extras would destroy
  opaque user data — so `POST /api/collections` may create independent rows.
  On connect, the client selects the earliest collection (creation time, then
  id); when the list is empty it creates a row and then **re-lists before
  claiming key material**. Two devices connecting concurrently therefore both
  converge on the earliest row instead of each claiming the row its own POST
  returned. Key material remains first-write-wins: a racing `PUT …/key` 409
  makes the loser fetch and adopt the authoritative key. Extra empty rows from
  a setup race remain harmless and are never selected while an earlier vault
  exists. This prevents the silent split-brain reproduced by
  `concurrent_connect_converges_to_one_vault` without a destructive server
  migration. → futo-notes-sync `session/connect.rs`; futo-notes-server
  `collections/routes.ts`, `db/migrations/009_restore_plural_collections.ts`
- **Clients re-point to the surviving vault automatically — cold start AND while
  running.** The client adopts the authoritative key the server returns from
  `PUT …/key` (so concurrent connects converge on one key, not just one
  collection id). A client pinned to a collapsed/deleted vault heals: the server
  signals a gone vault with **404**, which the client maps to
  `SyncErrorKind::CollectionGone` (message prefixed `collection-gone:`).
  - **Cold start:** native re-picks the vault on every `connect()` (it has no
    `resume()`); desktop `resume()` surfaces `CollectionGone`, which
    `ensureConnected` catches to fall back to `connectE2ee`.
  - **Already running:** the active-session pull path
    (`pull::pull_with_checkpoint`, including bootstrap with `since = 0`) surfaces
    `CollectionGone`, and the shared **live loop
    stops (terminal)** instead of spinning against the dead vault. Desktop's
    `syncE2eeAuto` catches it and re-points (`stopLiveSync` → `connectE2ee`);
    native `SyncManager` catches it — the typed `SyncError.CollectionGone` from
    `sync_now`, or the `collection-gone` string from the live loop's `on_error` —
    and re-runs `connectAndSync`.

  After re-pointing, the reset→reconcile→push re-uploads local notes to the
  survivor — no data loss for anything a device still holds. → futo-notes-sync
  `SyncSession` (terminal live error on collection-gone); syncServiceE2ee
  `{ensureConnected,syncE2eeAuto}`; SyncManager.{swift,kt} `healSession`

- Moving the whole vault folder to a new location (e.g. the Android Device/App
  storage switch → [app.md](../../app.md) "Vault location") is transparent to sync:
  the object map is keyed by **relative** filename (not absolute path) and the
  `.e2ee-state.json` travels inside the vault, so the session picks up at
  the new root with no re-upload — provided the move carries the dotfiles.
  Android storage migration synchronously closes a session-operation gate, then
  drains credential restore/heal, connect, manual sync, and live-resume work
  before gracefully canceling and joining the live task and awaiting the Rust
  session's cycle gate. It never aborts an in-flight cycle before that cycle
  installs its advanced in-memory/checkpoint state. It then takes the store's
  exclusive vault gate, so sync/editor/store/image writes cannot race the staged
  copy and manifest verification. →
  `SyncSession::stop_live_and_wait`, `SyncManager.quiesceForStorageMigration`,
  `NotesStore.migrateVault`, Android `storage/StorageMigrationGateTest`
