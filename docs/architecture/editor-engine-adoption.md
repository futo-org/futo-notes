# Adopting the Linedown editor engine

Client integration notes. Behavior authority: [portable core specs](../spec/editor/portable-core.md).
Session contract: [renderer handoff](text-first-editor-host.md), [desktop host](text-first-editor-desktop-host.md),
[merge handling](editor-merge-consumption.md). Field names come from the source types
(`crates/futo-notes-editor/src/types.rs`, `host/style_plan.rs`, `crates/futo-notes-ffi/src/editor/`,
`packages/editor/src/wasmPayloads.d.ts`).

## No migration

Notes stay Markdown files; opening and dropping an unchanged session writes nothing, and the store
saves the draft's exact bytes (final-newline spelling included). Linedown reads existing bytes
without rewriting them, though it interprets some differently (each line break displays as one;
a setext underline is not a heading). Sync payload and `AppState` are unchanged. Mobile has one
renderer and builds no web editor host.

## Projection traps for renderers

- Lists: `indent` (columns, tab = 4) and `level` (display nesting) differ; use `level` for geometry,
  keep the typed `marker`, never derive either from a sequence number.
- A list marker is one U+FFFC in display text standing for the marker's source through the space
  after it (task box included), an atom of kind `ListMarker`. Draw it from `ListDescription`; the
  user selects, deletes and types over it as one character. Offsets after it on the line shift by one.
- Code and table descriptions (`code_blocks`, `tables`) describe rendering, never a request to
  rewrite the fence or table. After a change that adds or removes rows or lines, or changes a table's
  columns or alignments, restyle the whole block range from its entry; a change's projection
  describes only the lines it re-read.
- Apply display changes and projection changes even when the visible replacement is empty. Respect
  revisions, selection affinity and the UTF-8/UTF-16 boundaries; never recreate Markdown
  interpretation in a shell.
- Exhaustive enum consumers must handle new style-plan variants (`ListRow`, `ListMarker`, `Tag`).

After a core or FFI change run `just build-rust-ios` / `just build-rust-android` before native tests
(M9); the app `AGENTS.md` files own device claims.
