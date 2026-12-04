# AGENTS.md — Shared Editor Contract

@README.md for the package overview.

- `src/wellFormed.ts` owns "no lone surrogate leaves the editor" (RC-48): the desktop `invoke` wrapper and clipboard writes use it to turn each into U+FFFD. Route any new exit path through it.

## Rule-change chain (filename, tag, preview, image)

1. Add the case, with the outcome the spec says it should have, to the hand-reviewed `tests/conformance/*.json` golden. Never regenerate goldens from either implementation.
2. Change this package and canonical Rust (`futo-notes-model` / `futo-notes-core`) until both satisfy it; `just check` runs both sides and the TS↔Rust differential.
3. Search Swift/Kotlin for un-fixtured sibling copies of the rule.
