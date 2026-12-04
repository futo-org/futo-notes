# futo-notes-editor

Portable exact-source editor engine; read `docs/spec/editor/portable-core.md` before changing it. Store save policy belongs in `futo-notes-store::StoreEditorSession`.

- Hosts apply each input immediately; worker acknowledgements never gate the view.
- `coordinates.rs` (native UTF-16 entry points): never clamp a foreign range or widen one across a surrogate pair.
- Selection-only updates leave source revisions and history unchanged.
- Literal source/display expectations (`tests/fixtures/engine/`, `tests/fixtures/linedown/`) are the oracle. `EditWork` budget tests (`tests/long_regions*`) may not go up.
- WebAssembly consumers: `just test-editor-wasm` (not in `just check`).
