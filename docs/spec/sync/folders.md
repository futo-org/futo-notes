## Folders

Every device syncing one vault lists the same folders: an empty folder, a
folder's rename, and a folder's deletion reach every device, and no folder
change ever produces a conflict copy. → `crates/futo-notes-sync/src/sync/folders.rs`,
`crates/futo-notes-sync/tests/server_integration/folder_sync.rs`

- Each folder is synced as its own encrypted record, named `<folder>/.futo-folder`
  inside the encrypted payload. The record is never a file on disk, and the
  server sees only an opaque object. A client from before folder records skips
  the name silently (not a syncable file), so mixed versions never fail or
  write it. → `a_client_without_folder_records_ignores_a_record_silently`
- A folder is recorded when it is visible (no dot-prefixed component), is not a
  symlink, and its name is one every platform can hold. Hidden folders
  (`.obsidian`, `.git`) and unportable names never sync as folders.
  → `folders::is_recordable`, `the_vault_scan_reports_every_visible_folder_and_no_other`
- A folder made on one device (empty or not, nested or not) appears on the
  others. → `an_empty_folder_created_on_one_device_appears_on_the_peer`,
  `nested_empty_folders_created_on_one_device_appear_on_the_peer`
- Deleting a folder removes it on the other devices, after the pull has applied
  every note change in the same cycle (the move-up of its notes, a note's
  delete), deepest folder first. → `deleting_a_folder_of_notes_removes_it_on_the_peer`,
  `deleting_a_folder_removes_its_nested_folders_on_the_peer`,
  `deleting_an_empty_folder_removes_it_on_the_peer`
- The removal is part of applying the pull, not of the shell's later
  note-list refresh, so a shell killed between the two still converges.
  → `a_folder_delete_survives_a_shell_that_missed_the_projection`
- A peer's delete removes the folder only when nothing but OS junk is left in
  it (`.DS_Store`, `._*`, `Thumbs.db`, `desktop.ini`, `.directory`,
  `ehthumbs.db`), and removes that junk with it. → `os_junk_files_do_not_keep_a_deleted_folder_alive`
- An object that can never be read (gone, or undecryptable) does not hold an
  update's adoption open; a transfer failure does, and adoption retries next
  cycle.
- **Content wins over a folder delete.** A folder that still holds anything
  else when a peer's delete arrives — a note or subfolder added here, an edit,
  a file sync does not carry such as a PDF — stays, and is recorded again on
  the next push, so it comes back on the deleting device with that content in
  it. Nothing in it is moved, parked or copied. → `a_note_added_during_a_concurrent_folder_delete_survives`,
  `a_subfolder_added_during_a_concurrent_folder_delete_survives`,
  `a_note_edited_during_a_concurrent_folder_delete_keeps_the_edit`,
  `a_file_sync_does_not_carry_keeps_a_deleted_folder`
- A folder lives until it is deleted: deleting or moving its last note leaves
  it on every device. → `deleting_the_last_note_keeps_the_folder_on_both_devices`,
  `moving_the_last_note_out_keeps_the_folder_on_both_devices`
- A folder rename or move reaches the other devices as the new folder plus the
  old folder's delete; its notes move as note renames.
  → `renaming_an_empty_folder_renames_it_on_the_peer`,
  `renaming_a_folder_of_notes_renames_it_on_the_peer`,
  `moving_a_folder_into_another_moves_it_on_the_peer`
- Two devices that create the same folder before seeing each other's record
  end with one folder; it holds a record from each, lives while either record
  does, and one device's delete removes both. → `both_devices_creating_the_same_folder_leaves_one_folder`,
  `both_devices_creating_the_same_folder_with_different_notes_merges_them`,
  `both_devices_deleting_the_same_folder_converges`
- A record create carries a mutation id saved before it is sent, so a retry
  after a lost response replays rather than recording the folder twice. A
  replay that finds the record already deleted by a peer applies that delete
  here. → `a_replayed_create_a_peer_since_deleted_removes_the_folder`
- A pulled folder that cannot be made here (a file stands at its path, a
  write error), or a peer's folder delete that cannot be carried out, keeps
  the pull cursor at that change, so the next pull retries it; the delete is
  never forgotten and undone by the next push. → `a_failed_removal_keeps_its_record_for_a_retry`
- **Spelling.** A record is filed under the directory the disk already holds
  for it when the names differ only in case or Unicode normalization (a
  case-insensitive disk). So `Work` and `work`, made on two devices before
  either synced, share one directory there and never delete each other; a
  disk that can hold both (Linux) keeps both. A folder counts as gone only
  when its exact spelling is gone, so a case-only rename (`Plans` → `plans`)
  syncs as a rename, and a case-insensitive peer respells its one directory.
  → `two_spellings_of_one_folder_share_its_directory_without_a_delete`,
  `a_case_only_rename_respells_a_lone_directory`,
  `a_case_only_folder_rename_renames_it_on_the_peer`
- **Signing out and back in.** Signing out keeps the folder records with the
  note ancestry, so a folder a peer deletes meanwhile is removed on sign-in
  (content written into it meanwhile still wins).
  → `a_folder_deleted_while_disconnected_is_removed_on_reconnect`,
  `a_folder_written_into_while_disconnected_survives_a_peer_delete`
- **Updating from a version without folder records.** The first cycle on the
  new version pushes notes as before, then reads every folder record on the
  server and creates each recorded folder missing here; it never reads a
  missing folder as a delete. From the next cycle on it records its own
  folders, so every device ends with the union of folders. A fresh connect's
  bootstrap pull reads the records itself. → `an_updated_device_adopts_recorded_folders_and_deletes_none`,
  `an_updated_device_records_folders_only_it_had`,
  `a_delete_after_an_update_still_reaches_both_devices`
  > **Gap:** while some devices still run a version without folder records,
  > folder deletes do not fully cross the version line. A folder deleted on an
  > updated device comes back once an old device holding it updates (the
  > update records the union). A folder deleted on an old device reaches
  > updated devices only as note moves, so it stays there, empty, and returns
  > to the old device when it updates. Deleting it again once every device has
  > updated removes it everywhere.
- Folder creates and removals count as local writes in the cycle summary, so
  every shell refreshes its folder list after a cycle that changed one.
