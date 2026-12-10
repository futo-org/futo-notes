# @futo-notes/editor

The toolbar manifest, the editor engine's payload types and the well-formed-text guard.

Desktop Tauri edits through the engine-backed desktop editor (`src/features/editor/desktop/`),
a view over the Rust editor engine (`crates/futo-notes-editor`, compiled to WASM). iOS and
Android use native views backed by Rust editor sessions and consume this package's generated
toolbar manifest.

Consumed as TypeScript source with no build step.
Path alias: `@futo-notes/editor` → `packages/editor/src`.

The note rules (titles, folder names, tags, previews, image names) are not here: the desktop
page asks the Rust rules themselves, compiled to wasm (`src/lib/rules.ts`,
`crates/futo-notes-rules-wasm`). `wellFormed.ts` keeps lone surrogates from leaving the editor.

## Manifests

`toolbar.ts` (the toolbar items, order, grouping, labels, icons and visibility) is the source of
truth for the native shells: `scripts/gen-toolbar-spec.ts` generates `ToolbarSpec.*` from it
(`just toolbar-spec`).

`wasmPayloads.d.ts` (`@futo-notes/editor/wasm-payloads`) holds the TypeScript shapes of the engine's
WASM payloads.

## Test

```bash
pnpm --filter @futo-notes/editor test
```
