# AGENTS.md — futo-notes-search

- Shell-agnostic: hosts pass a notes root, an index directory and a `StatusObserver`; never add a Tauri, Swift or Kotlin concept here.
- Keep the index directory outside the vault: an index file inside a vault would sync as a note.
- Only `futo-notes-store`'s `search.rs` constructs an engine and owns its per-vault lifecycle.
- Wait on `SearchStatus`, never a sleep (index readiness is timing-sensitive under load).

Beyond `just check`: `just test-search`, and `just bench-search` when indexing or query cost changed.
