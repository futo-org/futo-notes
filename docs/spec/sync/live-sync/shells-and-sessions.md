### Shell wiring, auto-push and sessions

- Live sync is also wired on **Tauri desktop** — Rust `e2ee_start_live` /
  `e2ee_stop_live` drive the same `SyncSession`, emitting
  `sync:live-state` (tracks stream health internally via `setLiveConnected`; no
  user-facing "Live" label is rendered) and
  `sync:live-synced` (carries the per-note `SyncSummary`, which the JS routes
  through the normal `handleSyncComplete` reconciliation so the open note + list refresh live;
  its arrival also advances the live edit epoch — see the draft-protection section).
  `ensureLiveSync()` starts the stream after the first successful sync; the 15 s
  poll remains the fallback. →
  `apps/tauri/src-tauri/src/sync/cycle_runner.rs`,
  `apps/tauri/src-tauri/src/sync/tauri_events.rs`,
  syncServiceE2ee.ts, syncManager.svelte.ts
- When a sync cycle changes the local notes tree, the note list (and the open
  editor's on-disk base) refreshes automatically so the change appears without
  any user action. Every shell passes the complete changed-id and rename report
  to the store-owned `refresh_external_changes`, which projects only affected
  rows at their canonical
  Rust-computed positions. Desktop applies the returned mutation before it
  reconciles the open note; native shells pass the complete `SyncSummary`
  through `SyncManager.onLocalTreeChanged` to `NotesStore.localTreeChanged`.
  That verb rechecks final filesystem state, so a
  callback racing a recreate/flush cannot delete the recreated row, and sends
  scoped changed/removed notifications to search. If scoped projection fails,
  a shell falls back to search reconciliation plus a full snapshot, then
  still delivers the summary so the open editor can reconcile from disk. →
  desktop `refreshNotesAfterSync` / `local_notes_refresh_external_changes`;
  iOS `FutoNotesApp` / `NotesStore.swift`; Android `MainActivity` / `NotesStore.kt`;
  futo-notes-store `refresh_external_changes`
  - The refresh fires on the core-computed `SyncSummary.localWritesApplied`, not
    only `downloaded`/`deleted` — a **push-side** clean merge (`MergedClean`)
    writes merged text to local disk while reporting `uploaded`, so gating on
    downloads/deletes alone let a stale open native editor's next autosave
    clobber the peer's merged-in edit (F2). → `SyncManager.wroteLocalChanges`
    (iOS/Android), guarded by `SyncManagerLocalTreeChangeGateTest` (Android) +
    `combine_summaries_carries_local_writes_applied` (core).
- **Local edits auto-push on Tauri desktop AND the native shells.**
  - Desktop: a local save, a note create/move/delete (`notes.svelte.ts`), or a folder
    create/rename/move/delete (`folderOperations.ts`),
    triggers a debounced push (`notifySaved` → `run_sync`),
    and the desktop live loop runs a full `run_sync` (push + pull) on each event,
    so a desktop edit propagates to peers automatically (debounce + SSE pull on the
    peer, well under a couple seconds). → autoSync.ts,
    `apps/tauri/src-tauri/src/sync/cycle_runner.rs`
  - Native (iOS/Android): every `NotesStore` mutation (write/create/delete/rename/
    move/createFolder) fires `NotesStore.onLocalChange` → `SyncManager.noteChanged()`
    → the Rust `SyncClient::note_changed()` write-once auto-push signal. The live
    loop debounces and pushes the edit; peers then receive it within ~1 s via SSE.
    Fire-and-forget and a no-op when not connected. → `NotesStore.onLocalChange`
    (wired in iOS `FutoNotesApp` / Android `MainActivity`), `SyncClient::note_changed`,
    futo-notes-sync `session/` (debounced push branch)
- The native session (auth token + vault key) is in-memory, but **all three
  shells persist the sync password in the OS secret store and auto-reconnect on
  a cold launch**, so live sync survives a force-quit / process death: iOS
  stores it in the Keychain (`kSecAttrAccessibleWhenUnlocked`); Android encrypts
  it with an Android Keystore AES-GCM key (alias `futo.sync`, ciphertext in
  SharedPreferences); desktop stores it in the OS keyring via the
  `e2ee_password_*` Tauri commands (Secret Service on Linux, Keychain on macOS,
  Credential Manager on Windows), scoped per-vault by the notes-root path so the
  dev `fake-notes` and prod `futo-notes` vaults never share a credential. The
  password is **never** written into the vault — desktop previously kept
  it as `e2eePassword` in `.app-state.json` under the notes root (F6), where
  vault backups and synced copies leaked it; on first
  load a legacy value is migrated into the keyring and the JSON field scrubbed
  (only after the keyring write is confirmed; an interleaved save can't strand
  the password, and a failed keyring write leaves the plaintext in place for a
  retry rather than losing it). A Linux desktop with **no Secret Service at
  all** (none on the session bus and none it can start — a bare Hyprland or i3
  session, or no session bus) keeps the password, vault key and session token
  instead in an unencrypted `.sync-secrets/secrets.json` under the app data dir,
  in a directory only that user can open; the dot keeps it out of the note list
  and the sync scan should a vault ever contain it (the app data dir itself is
  refused as a vault, see tauri-shell.md). No warning or dialog is shown — only
  a quiet line in the Settings sync section while a secret is in that file
  (tauri-shell.md): with no secret
  store there is nowhere to keep an encryption key, and a user who wants the
  secrets protected runs a Secret Service. Once one appears, the next read moves
  each secret into it and off disk; a secret replaced while it was away (a
  rotated refresh token) is read as the file's newer copy, which replaces the
  keyring's. A Secret Service that is present but
  refuses (a locked keyring, a cancelled unlock prompt) never sends a secret to
  that file: the session runs password-less, with no proactive prompt on the
  next launch — the connection metadata still marks sync as configured, so
  the Settings sync section keeps the password field available for the user to
  re-enter it on demand. Verified 2026-11-19 on a session bus with no Secret
  Service: connect → quit → relaunch reconnects and syncs with no password
  typed; Forget password removes that secret from the file. The file can stay
  holding only non-secret entries: a tombstone, so a delete made while the
  keyring was unreachable still wins when it returns, and a marker that a
  keyring has answered on this device, so a lookup it can't reach is an error
  rather than "no account". An install upgraded from a keyring-only version
  has no marker: with no Secret Service, a connected hosted vault (live
  `.e2ee-state.json`; a vault folder it cannot read counts) with neither its
  key nor its self-hosted password in the file (or forgotten from it) reads
  its hosted secrets as unreachable, never unclaimed. A keyring-less
  device keeps one of those in the file from its first connect. Limit: a vault
  keyed but never connected by an earlier version reads as new.
  The webview's file-system scope denies `.sync-secrets/`. A failed keyring _delete_ on disconnect/forget/Full
  reset surfaces a toast and sets a non-secret `pendingKeyringDeletion` marker
  in `.app-state.json` that the next launch retries. The tradeoff is shared and
  deliberate:
  storing the password on-device means device compromise → password → vault key.
  The stored password is cleared on explicit disconnect (after which a relaunch
  stays local), by Full reset (desktop `resetAllNotes` → `disconnectE2ee`
  deletes the keyring entry, M4), by a hosted connect — see "Exactly one
  sync credential exists at a time" under "Hosted sync" — and on Android by
  opening another notes folder (settings/native-shells.md, Storage). Verified on the emulator 2026-06-09: connect →
  `am force-stop` → relaunch reconnects silently (SYNCED); disconnect → relaunch
  stays LOCAL.
  On web (non-Tauri, not a shipping sync surface) there is no OS keyring, so the
  password is held in memory only and is deliberately not persisted across a
  page reload.
  → Keychain.swift _(iOS)_, SecureStore.kt _(Android)_,
  sync/password_store/ + syncServiceE2ee.ts _(desktop)_
- **Desktop self-hosted bearer tokens are kept in the per-vault OS keyring.**
  `.app-state.json` keeps the non-secret server URL and connection identity but
  never writes `e2eeAuthToken` for a new connection. A legacy token in that
  field is moved to the keyring and the field scrubbed on launch; when the
  keyring is unavailable, the app removes the plaintext token and can obtain
  a fresh one from its securely saved password. → appState.ts,
  syncServiceE2ee.ts, sync/password_store/ (`syncPassword.test.ts`)
- **An expired server bearer session reauthenticates transparently from the
  securely saved password without resetting sync state — in password mode.**
  This whole paragraph is about password mode, where the login password is also
  the vault secret and is on the device, so a 401 can be recovered from without
  asking anyone anything. Hosted sync stores no password and cannot do this: its
  expired session surfaces as "log in again" with every byte of sync state left
  alone (see "Hosted sync" above). Server bearer tokens
  have a fixed seven-day lifetime that authenticated activity does not extend;
  a 401 therefore does NOT mean the password changed. Desktop catches
  401 during cold `resume` and an active sync, stops the dead live loop, calls
  `connect` with the saved password, and retries once. iOS/Android catch the
  typed `Auth` error from a manual cycle and the terminal `auth:` live-cycle or
  live-connect signal and rebuild the client from Keychain/Keystore credentials.
  If secure credentials are unavailable, the original error remains visible
  instead of the recovery silently doing nothing. Reconnect
  does **not** call disconnect or delete `.e2ee-state.json`, so reconnecting to
  the same collection retains `max_version` + the object map and remains an
  incremental sync; **Reset connection** is an explicit destructive session
  reset and still causes a full bootstrap pull from cursor 0. On desktop, if
  the saved password was deliberately forgotten, entering it in Settings and
  pressing **Sync now** uses this same non-destructive reauthentication path
  (the old field cleared the typed password without using it). →
  syncServiceE2ee.ts, createSyncSettings.svelte.ts, SyncManager.swift /
  SyncManager.kt; guarded by
  syncServiceE2ee.test.ts, createSyncSettings.test.ts,
  `auth_cycle_errors_stop_and_emit_reauthentication_signal`, and
  SyncManagerDefaultsTest.kt
