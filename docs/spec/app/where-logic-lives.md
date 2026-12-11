## Where logic lives

- Note CRUD, rules, sync, search, and indexing logic live in Rust
  (`crates/futo-notes-*`), exposed **once** via the `futo-notes-ffi` UniFFI
  facade (iOS/Android) and `#[tauri::command]`s (desktop). Svelte / Compose /
  SwiftUI are thin shells that call in and render. →
  `docs/rules.md` §4 "Where logic lives"
- Deterministic note rules the page needs synchronously (title validation and
  sanitizing, tag names, image extensions) run as the same Rust compiled to a small wasm module
  (`crates/futo-notes-rules-wasm`), compiled synchronously when `src/lib/rules.ts`
  loads, so no keystroke waits on an IPC hop and no TS copy exists. A webview
  that refuses to compile it still mounts the shell: the failure is filed as a
  caught error and each rule then throws a named "unavailable" error.
  → src/lib/rules.ts, src/main.ts, tests/conformance
- The Tauri desktop Rust shell is a named adapter, not another domain layer.
  Its final module names, ownership boundaries, stable command/event surface,
  compatibility commands, watcher suppression, and inline-test convention are
  specified in [desktop-rust.md](../desktop-rust.md).
- The frontend Tauri platform boundary is owned by `src/lib/platform/tauri/`:
  `adapter.ts` owns construction plus notes-root and watcher lifecycle state;
  `storage.ts` owns non-note filesystem I/O; `images.ts` owns image persistence,
  URL policy, and capability state; clipboard access is part of `PlatformFS`;
  the remaining capability files own config/root policies; and
  `src/lib/platform/tauri.ts` is only the stable public composition facade.
- License parsing, verification, expiry, and activation are one Rust crate
  (`futo-notes-license`) projected to every shell; see
  [license.md](../license.md).
