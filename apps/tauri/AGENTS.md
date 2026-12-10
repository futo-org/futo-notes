# AGENTS.md - FUTO Notes Tauri App

Tauri v2 **desktop** shell. This is the **Tauri adapter**: a Rust backend that exposes the shared note domain (CRUD, rules, search, sync) to the Svelte UI via `#[tauri::command]`s, plus OS-level glue. The shared Svelte/TS layer (`src/`) owns the UI and reactive state and calls in. The Tauri mobile shell is retired — mobile ships as native SwiftUI/Compose in `apps/ios` / `apps/android`; see root AGENTS.md.

**Stack**: Rust + Tauri v2 + serde. Plugins: dialog, process, clipboard-manager, opener, fs, deep-link, updater, window-state, single-instance (desktop), mcp-bridge (debug).

From the monorepo root, prefer the `just` wrappers: `just tauri-dev`, `just tauri-build`, and `just test-rust-full`. (Mobile is native: `just ios-native` / `just android-native` / `just deploy-ios`.) Desktop dev pointed at production endpoints has no `just` wrapper any more — the command is preserved in `docs/agents/justfile-notes.md`'s "Removed recipes" section.

## Architecture

**The local note engine lives in Rust.** `futo-notes-model` owns pure decisions; `futo-notes-store` owns the durable vault, migrations, note/folder workflows, backlink repair, and search lifecycle. Tauri and UniFFI are projections of that same store. TypeScript owns presentation state but never reimplements a workflow.

`lib.rs` is only the crate map and public `run()` entry. `application.rs` is the composition root: it registers plugins, manages one `AppState`, installs startup services, and declares the complete `generate_handler!` surface. Long-lived note-store, watcher, and sync state are fields of `AppState`; commands never discover or manage independent state cells.

The desktop adapter is split by responsibility:

- **`local_notes.rs`**: the complete `local_notes_*` projection over one `LocalNoteStore`, including desktop trash policy.
- **`editor_host.rs`**: the `editor_*` commands for the text-first editor's portable page: one worker thread (`src-tauri/src/editor_host/worker.rs`) owns the attached note's `StoreEditorHost`, answers `HostRequest`s, checkpoints and renames (`editor_rename(title)`: one Store save-and-rename, named in the note's own folder) in order, and reports every save and every store-side move of the note (a watcher-seen rename included) as a stamped outcome (`editor:saved` or the command's reply); a switch opens the next note before releasing the previous one, and reloads the note it already holds (`editor_reload` reloads what a token holds); the Store refuses legacy `local_notes_save` writes to the attached note.
- **`sync/`**: `mod.rs` is only the module map. `tauri_commands.rs` owns the stable `e2ee_*` command surface, `agent_pairing_commands.rs` the agent-pairing one (server info, invites, Devices & access; each a forward to `futo_notes_sync::pairing`), `hosted_commands.rs` the `e2ee_hosted_*` one (hosted setup — sign-in, region, billing, checkout, create/unlock vault and the recovery key to save, account, devices, delete and restore, sign out; the engine's `HostedSetup` owns the sequence and this holds the attempt in progress, building one over the keyring when a cold start has none; `apps/tauri/src-tauri/src/sync/hosted_commands/loopback.rs` is the one-shot `127.0.0.1` listener the browser returns a sign-in to, which completes it in Rust), `cycle_runner.rs` wires manual/live push-first cycles, `frontend_contract.rs` owns serialization, `tauri_events.rs` translates callbacks, and `password_store/` keeps this device's E2EE sync secrets — the self-hosted password and
  session token, and the hosted vault key, session and storage refresh tokens, region,
  vault account, sign-in in progress and a recovery key not yet confirmed saved — in the OS keyring — or, on a Linux desktop with no Secret Service at all, a plain file under the app data dir (`apps/tauri/src-tauri/src/sync/password_store/device_store.rs`; never in the vault) — (a debug build launched with `FUTO_QA_EPHEMERAL_SECRETS=1` keeps them in memory instead, so QA rebuilds raise no keychain prompt), each overwritten
  in place. The session itself is the `sync: SyncSession`
  field on `AppState` — there is no separate session-state bridge module.
- **`vault_location.rs`**: the only authority for environment overrides, persisted custom roots, and the CRITICAL debug (`fake-notes`) / release (`futo-notes`) default split, and the refusal of the app data dir as a picked vault (`apps/tauri/src-tauri/src/vault_location/app_data_refusal.rs`).
- **`filesystem_watcher.rs`**: `notify` lifecycle, rename-cookie pairing, relative-path normalization, `fs:change` emission, and the typed one-shot `WatcherSuppression` service shared by note/folder/sync commands.
- **`image_commands.rs`**: every image the desktop saves into the vault, through `vault_fs` — webview bytes from a drop, pick or paste (`fs_save_image`) and the native clipboard bitmap (`fs_paste_clipboard_image`) — and showing a vault image: which file a note reference or an on-disk name names (`VaultImage`, references decoded by `futo_notes_image::vault_image_path`), its path for the asset protocol (`fs_image_path`) and its bytes from the checked handle for the fallback (`fs_read_image`), both only for a regular file inside the vault (`vault_fs::open_regular_file`).
- **`app_data.rs`**: app-data writes (`.app-state.json`, `.app-config.json`, crash logs) through `vault_fs` (`app_data_write`), so a vault that refuses them is marked unusable like one that refuses a note save.
- **`portal_vault.rs`**: document-portal vaults — path recognition, grant persistence, host-path display, and the watcher-backend reliability probe.
- **`app_menu.rs`**: the macOS application menu; frontend-performed items are forwarded as `app-menu` events whose ids the frontend shortcut registry dispatches on.
- **`puppet_input.rs`**: `puppet_pointer`, the debug-only command behind `just puppet click`/`drag`/`scroll`/`hover`: builds a platform mouse or wheel event and hands it to this window's own web view (an `NSEvent` to the WKWebView, a `GdkEvent` to WebKitGTK, DevTools `Input.dispatchMouseEvent` on WebView2), so the page sees trusted, hit-tested input without anything reaching the window server or the window being activated (M24).
- **`puppet_keys.rs`**: `puppet_key`, the debug-only command behind `just puppet type`/`press`: the keyboard's counterpart of `puppet_pointer`, each key described once and sent the same three ways.
- **`puppet_notes_dir.rs`**: `puppet_notes_dir_refusal`, the debug-only check behind `SetNotesDirectory`: a path is accepted only if it resolves, symlinks followed, inside `FUTO_NOTES_DATA_DIR` (M3).
- **`puppet_screenshot.rs`**: `puppet_screenshot`, WebKitGTK's snapshot of the web view, for `just puppet screenshot` on Linux, where the debug bridge has no capture.
- **`open_url_behind.rs`**: `open_url_behind`, a link opened without its browser coming forward (Mod+click or a middle click on a web address in a note) — on macOS `open -g` into the default browser; Windows and Linux have no such open, so there it is the opener plugin's, in front. Owns the scheme guard both openers share.
- **`dev_console_log.rs`**: `dev_console_log`, compiled into debug builds only: the webview console's lines (`src/lib/platform/installDevConsoleForwarding.ts`) written with `log_to_stderr!` as `[webview]` lines.
- **`dev_log_file.rs`**: `start_dev_log_file`, compiled into debug builds only: with `just tauri-dev --log`, every `log_to_stderr!` line of this run also written to `$FUTO_NOTES_DATA_DIR/tauri-dev.log`, a new file each launch, which `just desktop-logs` reads.
- **`dev_open_url.rs`**: how a debug build opens what an agent pressed — behind the window (`open_url_behind.rs`) in `FUTO_DEV_BROWSER` (Safari when unset), so an agent pressing "Buy a license" never brings a browser over the developer's window. Links a person clicks in the dev app go the same way, by design. Linux and Windows debug builds use the opener plugin, as every release build does for an open in front.
- **`window_reveal.rs`**: `window_reveal` shows the initially hidden window once the shell paints, or from a timeout fallback if the frontend never does (so a frontend that never paints cannot hide the app); in release builds the call that reveals it also focuses it (the OS may not activate a relaunch).
- **`window_state.rs`**: the window-state plugin, with its own record for a window on native Wayland (`.window-state-wayland.json`, no position), since its saved screen-pixel size means a different window there than under X11/XWayland.
- **`window_minimum.rs`**: grows a window whose restored size is below the configured `minWidth`/`minHeight` back up to them.
- **`device_identity.rs`**: names this computer for every sign-in (hostname + a random id kept in the app data dir, `FUTO_NOTES_DATA_DIR` when sandboxed) through `futo_notes_sync::set_device_identity`, from `setup`; also the hostname the QR pairing sheet shows.
- **`instance_journal.rs`**: installs the instance journal (`futo_notes_core::journal`) under the app data dir.
- **`license.rs`**: the desktop projection of `futo-notes-license` — where the key/activation pair is stored, the single activation request, and `futonotes://` deep-link delivery. Owns no license rule; the crate owns every one.
- **`system_trash.rs`**: recoverable desktop delete policy plus the headless hard-delete fallback.
- **`platform_integration.rs`**: Linux log/theme/decorations (and a drag's motion kept from the undecorated window's resize border, so it reaches the page), the NVIDIA-only WebKitGTK software-render (DMA-BUF) workaround, the WebKitGTK 2.52 no-AVX JavaScriptCore workaround (`apps/tauri/src-tauri/src/platform_integration/no_avx_cpu.rs`), single-instance setup, Unix file-descriptor preparation, and the debug-only macOS App Nap opt-out (so a backgrounded QA app keeps answering `just puppet`).
- **`updater_commands.rs`**, **`panic_reporter.rs`**: updater capability and Rust crash persistence.
- **`background_tasks.rs`**: the shared `spawn_blocking`/thread boundary and uniform join/I/O error mapping.
- **`main.rs`**: process entry point; only calls `run()`.

Unit tests live inline at the bottom of their owning module in a `#[cfg(test)] mod tests { ... }` block. Test adapter-specific mapping and behavior here; canonical note workflows are tested in their owning crate. Do not add forwarding `_impl` functions solely to repeat those tests.

TypeScript handles reactive note projection state, preferences, and sync coordination. Note/folder/search calls go through `localNoteStore.ts` to `local_notes_*`; there is no plugin-fs or client-index path for notes.

## Key Patterns

- **Atomic writes**: `LocalNoteStore` uses `futo_notes_core::files::write_atomic_text()` (flushed same-directory temp + rename). TypeScript does not write Markdown.
- **Path safety**: pushed DOWN into the crates — `futo_notes_core::files::safe_note_path` and `futo-notes-model`'s folder primitives. Desktop code resolves the vault only through `vault_location.rs`; compatibility commands may not hand-build paths. TypeScript has `pathSafety.ts` for paths it forms before a command call.
- **Filesystem watcher**: `filesystem_watcher.rs` watches the vault for external edits and emits `fs:change`. The store's `BeforeWrite` projection registers every affected path before the first filesystem syscall. Suppression is one-shot, so it cannot hide a later external edit inside the five-second expiry window.
- **Platform configs**: `#[cfg(target_os = "...")]` and `#[cfg(debug_assertions)]` for platform/build-specific behavior.
- **Tauri test tempdirs** use `temp_dir().join(format!(...))` + an `AtomicU32` counter + the pid. Env-var tests serialize on a `static Mutex`.
- **Commands are projections**: the `local_notes_*` surface projects the one `LocalNoteStore` in `AppState`. Do not recreate filesystem or search workflow logic in an adapter.

## Dev Ports

| Target | Port | Command |
|---|---|---|
| Desktop | 5200 + worktree slot (`scripts/lib/slot.mjs`) | `just tauri-dev` |

(Mobile is native now — see `apps/ios` / `apps/android` and root AGENTS.md.)

## Tauri MCP

Debug builds include the MCP bridge, for JS evaluation and screenshots; acting on the app is `just puppet` (root AGENTS.md §9).

The test harnesses (`just test-cross-platform`, `tests/lib/tauri-test-client/`) set sync up through the dev-only webview hook:

- `await window.__testSync.connect(serverUrl, password)` — password-mode login
- `await window.__testSync.status()`
- `await window.__testSync.syncNow()`
- `await window.__testSync.disconnect()`
- `await window.__testSync.pauseAutoSync()`
- `await window.__testSync.resumeAutoSync()`

The hosted half (Log in with FUTO) is on the same object. It sees who is signed in and
never a session or storage token — no command hands one to the webview, in debug builds
either:

- `await window.__testSync.connectHosted({ serverUrl, regionId, recoveryKey, stopAtStep })` —
  runs the wizard to a first sync, whichever shape the account is in: a new vault's
  recovery key is confirmed saved on the way, an existing vault is unlocked with
  `recoveryKey`
- `window.__testSync.hostedProgress()` — which step it is on, the URL it is waiting
  on a browser to visit, the recovery key the save screen showed, a live pairing payload
- `await window.__testSync.newRecoveryKey()` — the account card's New recovery key,
  confirmed saved; answers the new key
- `await window.__testSync.hostedAccount()` — email, region, pending purge, billing, banner
- `window.__testSync.hostedRefusalBanner()` — the banner the last cycle earned, with no billing read
- `await window.__testSync.hostedSubscribe()` — the paused-sync banner's checkout
- `await window.__testSync.deleteHostedAccount()` / `.restoreHostedAccount()` — signs in
  again (published on `hostedProgress()`) when the server wants a recent sign-in
- `await window.__testSync.hostedDevices()` / `.revokeHostedDevice(id)`
- `await window.__testSync.showPairingCode()` / `.acceptPairing(scanned)` — the two pairing sides
- `await window.__testSync.hostedSignOut()` / `.forgetHosted()`

Notes:
- Desktop dev server URLs use `127.0.0.1`
- `connect()` clears cached E2EE state first so sync state does not bleed across backend switches
- The same test hooks are available in debug builds created with `VITE_INCLUDE_TEST_HOOKS=true`, which is how `just test-cross-platform` drives the app
- `connectHosted()` never opens a browser: it publishes the URL on `hostedProgress()`
  and waits, so the caller follows it (`tests/lib/hosted-stack-browser.mjs` does, as a
  test user through mock-oidc's `/test/authorize`, ending at the app's loopback listener).
  `serverUrl` is required — the compiled-in hosted address is the real service.
- Puppet signs in the same way with `DebugSignIn {sub}`, which begins a sign-in without
  opening the browser when none is waiting: the debug-only
  `e2ee_hosted_debug_finish_sign_in` follows the sign-in URL through a local hosted test
  stack and delivers the redirect to the listener. It refuses anything but loopback hops,
  and a release build compiles none of it.

## Building & Testing

```bash
just tauri-dev       # Desktop dev (XWayland on Linux; FUTO_DEV_WAYLAND=1 for Wayland)
just tauri-build     # Production desktop build
just test-rust-full  # Full Rust workspace, this crate included (creates dist/ first)
```

Desktop dev pointed at production endpoints has no `just` wrapper any more — the command is
preserved in `docs/agents/justfile-notes.md`'s "Removed recipes" section.

(Mobile builds are native: `just ios-native` / `just android-native` / `just deploy-ios` — see root AGENTS.md.)

For a focused direct Cargo test, first run `mkdir -p dist` from the repository root.
`tauri::generate_context!` requires that frontend directory even for library tests; it may be
empty for this purpose. `just test-rust-full` creates it before running the workspace.

## Verification (Required)

| What changed | Run |
|---|---|
| Desktop adapter logic (`apps/tauri/src-tauri/src`) | `cargo test -p futo-notes-tauri --lib` + `just test-rust-full` |
| New `#[tauri::command]` | Test command-specific mapping/behavior, then `just test-rust-full` |
| Tauri config / capabilities | `just tauri-dev` → manual smoke test |

A new `#[tauri::command]` is not done until it is registered in `application.rs`'s
`generate_handler!` surface **and** added to the matching TypeScript shim — a command registered
but never called (or invoked under a name that isn't registered) fails
`just check-command-reachability`. Mutations must register watcher suppression before writing.
Dep-guard: portable crates must not pull `tantivy`/`ort` (`scripts/check-rust-dependency-boundaries.mjs`, run by CI `test:rust:workspace`).

## Constraints

- **`window.confirm()`/`window.alert()` don't work in Tauri's webview.** Use `confirmDialog()` (`src/shared/dialogs/confirmDialog.ts`); a direct `@tauri-apps/plugin-dialog` import outside `src/lib/platform/**` fails `just check-platform-discipline`.
- **Single-instance** (desktop only): second launch focuses the existing window. Kill stale processes when testing binary swaps.
