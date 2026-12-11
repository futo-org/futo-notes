# @futo-notes/editor

Shared note rules, the title manifest and the editor engine's payload types.

Desktop Tauri edits through the engine-backed desktop editor (`src/features/editor/desktop/`),
a view over the Rust editor engine (`crates/futo-notes-editor`, compiled to WASM). iOS and
Android use native views backed by Rust editor sessions and consume this package's generated
title manifest. The toolbar manifest is Rust's (`crates/futo-notes-editor/src/host/toolbar_manifest.rs`),
read by every shell at startup.

Consumed as TypeScript source with no build step.
Path alias: `@futo-notes/editor` → `packages/editor/src`.

This package owns the sanctioned synchronous TypeScript mirrors of the Rust note rules needed
in hot paths — filename/title (`filename.ts`), tags (`tags.ts`), image filename classification
(`images.ts`) and note previews (`preview.ts`) — plus `wellFormed.ts` (no lone surrogate leaves
the editor). Cross-language fixtures in `tests/conformance/` keep those mirrors aligned with Rust.

## Manifests

The title rules in `filename.ts` are the source of truth for the native title filter:
`scripts/gen-title-spec.ts` generates `TitleSpec.*` from them (`just title-spec`).

`wasmPayloads.d.ts` (`@futo-notes/editor/wasm-payloads`) holds the TypeScript shapes of the engine's
WASM payloads, generated from the Rust types (`just editor-payload-types`; a stale copy fails
`cargo test -p futo-notes-editor`). Never edit it by hand.

## Test

```bash
pnpm --filter @futo-notes/editor test
```
