# AGENTS.md - FUTO Notes Tauri App

Tauri v2 **desktop** shell: a Rust adapter that projects the shared note domain to the Svelte UI via
`#[tauri::command]`s, plus OS glue. Mobile is native (`apps/ios`, `apps/android`). Use the `just`
wrappers (`just tauri-dev`, `just tauri-build`, `just test-rust-full`); desktop dev against production
endpoints is preserved only in `docs/agents/justfile-notes.md` ("Removed recipes").

## Architecture

- **Commands are projections.** `futo-notes-store` owns the durable vault and every note/folder
  workflow; `local_notes_*` projects the one `LocalNoteStore` in `AppState`. Never recreate filesystem
  or search logic in the adapter; TS never reimplements a workflow and never writes Markdown.
- `application.rs` is the composition root: plugins, one `AppState`, and the complete
  `generate_handler!` surface. Long-lived state are `AppState` fields; commands never create their own
  state cells. `lib.rs` is the crate map; `main.rs` only calls `run()`.
- **`vault_location.rs` is the only authority** for the vault root: env overrides, persisted custom
  roots, and the CRITICAL debug (`fake-notes`) / release (`futo-notes`) split (M3). Compatibility
  commands never hand-build paths (`safe_note_path` lives in the crates).
- **Watcher suppression.** `filesystem_watcher.rs` emits `fs:change`; the store's `BeforeWrite`
  registers every affected path before the first syscall. Suppression is one-shot, so it cannot hide a
  later external edit. Mutations register it before writing.
- **Editor host.** `editor_host.rs` and its `worker.rs` relay the desktop editor's requests to
  one worker per attached note; the Store refuses legacy `local_notes_save` of the attached note.
  Invariants: `docs/architecture/text-first-editor-desktop-host.md`.
- **Secrets.** `password_store.rs` (in `sync/`) keeps sync secrets in the OS keyring, never on disk
  (`FUTO_QA_EPHEMERAL_SECRETS=1` in a debug build keeps them in memory so QA raises no keychain prompt).
- **Debug-only input.** `puppet_*.rs` give `just puppet` trusted input without touching the window server
  (M24). `puppet_notes_dir.rs` accepts only paths inside `FUTO_NOTES_DATA_DIR` (M3).
- Unit tests live inline in `#[cfg(test)] mod tests`; canonical workflows are tested in their crate.
  No forwarding `_impl` functions just to repeat those tests. Env-var tests serialize on a `static Mutex`.
- Note/folder/search calls from TS go through `localNoteStore.ts`; there is no plugin-fs path for notes.

## Test hooks

The harnesses (`just test-cross-platform`, `tests/lib/tauri-test-client/`) drive sync through
`window.__testSync` (dev-only; `VITE_INCLUDE_TEST_HOOKS=true` enables it in debug builds); the
object in `src/` lists its methods. Hosted hooks see who is signed in, never a token.
`connectHosted()` never opens a browser: it publishes the URL on `hostedProgress()` and the caller
follows it (`tests/lib/hosted-stack-browser.mjs`); `serverUrl` is required because the compiled-in
address is the real service. Puppet's `DebugSignIn {sub}` uses the debug-only
`e2ee_hosted_debug_finish_sign_in`, which refuses anything but loopback hops. Dev server URLs use
`127.0.0.1`. Debug builds include the MCP bridge (JS evaluation, screenshots); acting on the app is
`just puppet` (root AGENTS.md section 9).

## Building and testing

For a focused direct `cargo test`, run `mkdir -p dist` at the repo root first
(`tauri::generate_context!` needs it); `just test-rust-full` does it for you.

| What changed | Run |
|---|---|
| Adapter logic | `cargo test -p futo-notes-tauri --lib` + `just test-rust-full` |
| New `#[tauri::command]` | command-specific test, then `just test-rust-full` |
| Tauri config / capabilities | `just tauri-dev` manual smoke test |

A new command must be registered in `generate_handler!` and added to the matching TS shim
(`just check-command-reachability` fails otherwise). Portable crates must not pull `tantivy`/`ort`
(`scripts/check-rust-dependency-boundaries.mjs`).

## Constraints

- `window.confirm()`/`alert()` do not work in the webview: use `confirmDialog()`
  (`src/shared/dialogs/confirmDialog.ts`).
- Single-instance: a second launch focuses the existing window; kill stale processes when testing
  binary swaps.
