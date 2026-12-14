# @futo-notes/editor

The editor engine's WASM payload types and the well-formed-text guard.

Desktop Tauri edits through the engine-backed desktop editor (`src/features/editor/desktop/`),
a view over the Rust editor engine (`crates/futo-notes-editor`, compiled to WASM). iOS and
Android use native views backed by Rust editor sessions and do not use this package. The toolbar
items and title rules are Rust's (`crates/futo-notes-editor/src/host/toolbar_manifest.rs`,
`futo-notes-model`), which every shell reads directly.

Consumed as TypeScript source with no build step.
Path alias: `@futo-notes/editor` → `packages/editor/src`.

The note rules (titles, folder names, tags, previews, image names) are not here: the desktop
page asks the Rust rules themselves, compiled to wasm (`src/lib/rules.ts`,
`crates/futo-notes-rules-wasm`). `wellFormed.ts` keeps lone surrogates from leaving the editor.

## Payload types

`wasmPayloads.d.ts` (`@futo-notes/editor/wasm-payloads`) holds the TypeScript shapes of the engine's
WASM payloads, generated from the Rust types (`just editor-payload-types`; a stale copy fails
`cargo test -p futo-notes-editor`). Never edit it by hand.

## Test

```bash
pnpm --filter @futo-notes/editor test
```
