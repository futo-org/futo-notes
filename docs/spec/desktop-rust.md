# Desktop Rust Adapter — Architecture Spec

The Tauri crate is a desktop projection over shared Rust services. It owns IPC,
application composition, watcher events, trash policy, updater integration, and
other OS glue. It does not own a second note architecture.

## Ownership

- `futo-notes-model`: deterministic note rules only.
- `futo-notes-core::files`: cross-platform path and atomic-file safety
  primitives only.
- `futo-notes-store`: durable Markdown layout, migrations, note/folder
  workflows, collision resolution, backlink rewrites, conditional flushes, and
  the single search lifecycle.
- `futo-notes-sync`: sync/session behavior, outside the local-note rewrite.
- Tauri and UniFFI: projections of the same store contract.

`AppState` owns exactly one `LocalNoteStore` for the resolved vault, one watcher,
and the sync/session state. Commands never create independent note or search
owners.

## Module map

| Module                                     | Responsibility                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `application.rs`                           | Builder, plugins, setup, managed state, complete command registration.                                                                                                                                                                                                                                                                                   |
| `application_state.rs`                     | The single desktop state aggregate.                                                                                                                                                                                                                                                                                                                      |
| `local_notes.rs`                           | `local_notes_*` projection, including desktop note/folder trash policy.                                                                                                                                                                                                                                                                                  |
| `filesystem_watcher.rs`                    | Recursive watcher, normalized events, rename pairing, and typed one-shot suppression.                                                                                                                                                                                                                                                                    |
| `vault_location.rs`                        | Custom-root persistence, vault availability reporting, and the debug/release default-root safety split.                                                                                                                                                                                                                                                  |
| `image_commands.rs`                        | Image saves through the vault boundary: webview bytes (`fs_save_image`) and the clipboard bitmap (`fs_paste_clipboard_image`); and showing one (`VaultImage`: a note reference or an on-disk name): its path for the asset protocol (`fs_image_path`) and its bytes from the checked handle (`fs_read_image`), only for a regular file inside the vault. |
| `app_data.rs`                              | App-data writes (`.app-state.json`, `.app-config.json`, `.crashlogs/`) through the vault boundary (`app_data_write`).                                                                                                                                                                                                                                    |
| `app_menu.rs`                              | macOS application menu; frontend items forwarded as `app-menu` events.                                                                                                                                                                                                                                                                                   |
| `window_reveal.rs`                         | Reveals the hidden window once the shell paints, with a timeout fallback; focuses it in release builds.                                                                                                                                                                                                                                                  |
| `instance_journal.rs`                      | Installs the instance journal under the app data dir.                                                                                                                                                                                                                                                                                                    |
| `license.rs`                               | The paid-client-license projection: stored pair, the one activation request, and the `futonotes://` scheme.                                                                                                                                                                                                                                              |
| `background_tasks.rs`                      | Shared blocking-task boundary and uniform join/I/O error mapping.                                                                                                                                                                                                                                                                                        |
| `system_trash.rs`                          | Recoverable delete with headless hard-delete fallback.                                                                                                                                                                                                                                                                                                   |
| `sync/*`                                   | Tauri wiring for the shared sync session/orchestrator.                                                                                                                                                                                                                                                                                                   |
| `platform_integration.rs`                  | Linux integration, single-instance behavior, and process setup.                                                                                                                                                                                                                                                                                          |
| `portal_vault.rs`                          | Document-portal vaults: path recognition, grant persistence, host-path display, and the watcher-backend reliability probe.                                                                                                                                                                                                                               |
| `updater_commands.rs`, `panic_reporter.rs` | Updater policy, the check → download → install → restart workflow, and crash persistence.                                                                                                                                                                                                                                                                |

## Local-note IPC

The current frontend contract is:

- `local_notes_bootstrap`, `local_notes_startup_listing`, `local_notes_snapshot`,
  `local_notes_inventory`
- `local_notes_read`, `local_notes_exists`, `local_notes_save`
- `local_notes_delete`, `local_notes_move`
- `local_notes_create_folder`, `local_notes_rename_folder`,
  `local_notes_move_folder`, `local_notes_delete_folder`
- `local_notes_reset`, `local_notes_reset_check`
- `local_notes_scrub_crash_report`
- `local_notes_search`, `local_notes_wait_until_search_ready`,
  `local_notes_rescan`, `local_notes_refresh_external_changes`

These commands expose workflow-shaped results. `local_notes_save` commits the
body, optional rename, collision resolution, and every resolvable backlink
rewrite under one store lock. It refuses the note attached to the editor, which
saves only through the `editor_*` commands; their saves park a draft that
diverged from the peer instead of overwriting it.
Note and folder workflows also return the
post-commit folder projection. TypeScript applies that result without a
follow-up vault scan and never predicts it.

Old `notes_*`, note-related `fs_*`, and independent `search_*` commands are not
compatibility requirements and must not be reintroduced.

## Watcher and atomicity

- Every store mutation is serialized.
- Note reads, writes, creates, and moves use the core's shared vault-relative
  filesystem boundary, and so do the app data and images the desktop writes beside
  them. Symlinked parent components and note leaves are refused.
  Unix operations pin no-follow directory handles through the final syscall;
  path-based OS trash and the Windows fallback preflight every component.
  A note write fails when its directory fsync fails, except on a filesystem
  with no directory fsync (EINVAL, ENOSYS, ENOTSUP) and on Windows; the bytes
  are then installed, so the note is stamped and indexed and the save is retried.
  Creates and moves stay best-effort, as they have already changed identity.
  Sync's journal-facing operations require directory durability before
  acknowledging progress.
  → `futo-notes-core::files::vault_fs`, `futo-notes-store::paths`
- Before the first filesystem syscall, the store reports the complete planned
  `FileChange` set through `BeforeWrite`; desktop registers those paths in the
  one-shot watcher suppressor.
- Atomic Markdown writes use a flushed, short-named temporary file in the same
  directory followed by rename. Case/normalization-only renames use a hidden
  temp hop and restore the source if the second hop fails.
- A temp that vanishes before it is installed (a file-provider agent such as
  iCloud Drive or Dropbox can take it) is written once more, for notes, app data
  and images alike. →
  `vault_fs::contract_tests::*::a_temp_file_taken_before_install_is_written_again`
- A crash mid-save can leave its hidden `.sf-wtmp-*` temp in the vault. Opening
  the vault, under the vault guard, deletes those older than 10 minutes at the
  root and in non-dot note folders. A younger one may belong to a save in
  another process. Rename hops (`.sf-hop-*` and the older `.sf-tmp-*`) hold the
  only copy of a note and are never swept. →
  `files::parked_backup::tests::recover_sweeps_the_temp_a_crash_left_behind`
- Bootstrap also sweeps parked writes in folders returned by rename recovery
  before the first note scan. → `LocalNoteStore::prepare_bootstrap`
- A watcher echo consumes one suppression entry. A later external edit inside
  the expiry window is therefore still delivered.
- After a Full reset that failed partway, every suppression entry whose path is
  still on disk is dropped: no echo comes for a note the reset could not
  remove. → `local_notes_reset`, `WatcherSuppression::forget_paths_still_on_disk`
- A failed `local_notes_reset` rejects with a variant, not a sentence:
  `{ kind: "incomplete", notesLeft }` when it removed what it could (`notesLeft`
  null when a folder left cannot be read), `{ kind: "refused" }` when the folder
  owner rule refuses this build the folder (nothing removed), otherwise
  `{ kind: "failed" }`; each carries a `reason` for the log only. The frontend
  asks `local_notes_reset_check` (the same owner check, writing nothing) before
  it pauses or disconnects sync, so a refused reset changes nothing; a refusal
  from `local_notes_reset` itself comes after sync was stopped, and the frontend
  reports it as `failed`. →
  `ResetFailure`
- External changes are projected back into the store and trigger one index
  reconcile plus one frontend snapshot refresh.
- The backend is chosen per vault, not per platform: a root on the document-portal
  mount is watched by polling (`portal_vault::inotify_is_unreliable` — a doc-mount
  path check, deliberately **not** a general FUSE probe: other FUSE filesystems
  such as sshfs may share the blind spot, but polling's cost is not charged on a
  guess until one is measured), because inotify there reports only the writes made
  through that same mount and is silent about every external editor. An external edit therefore
  appears within one poll interval (4 s) rather than immediately. The poll backend
  signals an edited file as a `WriteTime` metadata event, which is treated as a
  change under polling and as noise under the native backends. A watcher that fails
  to start is reported to the frontend, never only logged. →
  `filesystem_watcher::WatchMode`, `portal_vault::inotify_is_unreliable`

  > **Gap:** _(Desktop, polled vaults only)_ **A concurrent external edit can be
  > swallowed by self-write suppression.** The poll backend coalesces everything
  > that happened to a file since its last pass into one event, so an app save and
  > an external editor's write to the _same_ note inside one interval arrive as a
  > single event — which the one-shot suppression consumes as the app's own echo,
  > leaving the external edit unobserved until something else touches the file.
  > Under inotify the same race exists but its window is milliseconds; polling
  > widens it to the whole interval — structurally: the suppression window (5 s)
  > must outlive a poll interval (4 s) or the app's own saves would re-ingest as
  > external edits, so a polled vault's swallow window is always one full
  > interval. Closing it needs suppression to carry what was
  > written, not just which path, so a coalesced event with different content is
  > delivered instead of consumed. Only reachable on a document-portal vault, the
  > only root that polls.

## Safety boundaries

- `vault_location.rs` alone selects the active root. Debug defaults to
  `~/Documents/fake-notes`; release defaults to `~/Documents/futo-notes`, except a
  build carrying a dev identifier (the release-mode localdev build is
  `com.futo.notes.dev`), which defaults to `fake-notes`.
  The frontend delegates default selection through `resolve_default_notes_root`
  in `src/lib/platform/tauri/notesRoot.ts`; it never reconstructs either path. The
  root its filesystem adapter uses comes from `resolve_notes_root`, which refuses a
  folder the dev/prod owner rule forbids (vault-location.md), so a refused folder is
  never read or cleaned from JS.
- The default root is created on first use; a **custom** root is not. A custom
  root that has gone missing fails every command with the vault-unavailable
  error (`vault_location::VAULT_UNAVAILABLE`; the shell shows the unusable-vault
  banner, see settings.md) rather than being recreated, so notes are never written into an empty directory
  standing where the vault used to be. `vault_status` reports that state without
  touching the vault, which is what keeps the recovery UI reachable.
- A default root that cannot be created (Windows Controlled Folder Access refuses
  `Documents\futo-notes` while `Documents` stays readable) is unavailable in the
  same way: the setup hook creates the default root before the webview loads, so
  `vault_status` stays read-only and reports a default that is not a directory as
  `available: false`; the recovery UI appears instead of an empty app. App-data
  writes and image saves resolve their root through `vault_location` like a note
  command, so they too recreate a missing default root and never a custom one, and
  a Rust panic report is dropped rather than recreating a vanished vault for its
  `.crashlogs`. →
  `vault_location::tests::a_default_root_that_cannot_be_created_is_reported_unavailable`,
  `futo_notes_core::panic_reporter::tests::a_crash_never_recreates_a_missing_vault`
- A root that is a directory but refused to let a file or folder be created
  directly in it for want of permission (Controlled Folder Access over an existing
  folder, a read-only mount, a folder owned by another user) is also unavailable.
  Only a create directly in the root counts — one read-only subfolder fails only
  its own writes — and only creation: a refused rename or delete is usually another
  process holding the file. Controlled Folder Access answers a blocked create, of a
  folder (crash 1739) or of a file in an existing folder, with ERROR_FILE_NOT_FOUND
  (os error 2), which counts on Windows. `vault_fs`
  records the first such refusal of any write through it — a note, a folder, app
  data, an image — process-wide and `vault_status` reports it as `accessRefused`;
  nothing writes to the vault to find out. →
  `vault_fs::contract_tests::only_a_permission_refusal_directly_in_the_root_counts`,
  `*::a_refused_create_in_the_root_marks_the_vault_access_refused`,
  `*::a_refused_create_in_a_subfolder_leaves_the_vault_usable`,
  `vault_location::tests::a_root_that_refused_a_write_is_unavailable`,
  docs/qa/windows-controlled-folder-access.md
- Note IDs and folder paths are validated beneath the root; traversal and root
  deletion are refused.
- Destination collisions are folded by case and Unicode normalization, then
  resolved with deterministic `-2`, `-3`, … suffixes. Existing notes are never
  overwritten by a create, rename, move, or folder move-up.
- Folder delete moves every note to the parent before removing the remaining
  tree. Failed moves roll back; the vault root is never a valid target.
- Desktop deletes use OS trash where available; native shells delete directly.

## Events

The watcher continues to emit `fs:change`; sync continues to own its progress
and live-state events; Linux theme integration continues to emit
`linux-theme-changed`. Search has no independent event/state cell—the frontend
asks the local-note store for readiness.
