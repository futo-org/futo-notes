# AGENTS.md — futo-notes-store

**The** local note engine: every shell reaches note CRUD through it, and nothing else may read or write the vault.

- **Every mutation takes the `gate` and `vault_mutation_guard()`.** A caller that reads, decides, then calls back in creates a check-then-act race (one resurrected a deleted note). If two calls must happen in order, add one workflow here. Test any new check-then-act path with the two `#[cfg(test)]` fault-injection hooks, not timing.
- **The rename journal is the one exception:** sync binds, claims and acknowledges intents under the vault guard only, touching only the journal file. Add no other writer outside the gate; extend the journal's surface instead. Unknown journal versions fail closed, untouched; downgrading with a pending intent loses that rename's identity.
- **`MutationResult` is the complete post-commit projection** (positions, collision-resolved ids, renames, warnings); shells apply it verbatim. Sort order lives only in `vault.rs`.
- **`flush_draft`/`flush_draft_merged` is the save verb; raw save primitives stay private.** A stale editor parks its draft rather than overwriting the peer. Read `docs/adr/0001-shells-are-projections.md` before touching this surface.
- **Platform-divergent fs ops** (no-replace create, atomic move, missing-parent semantics) go through core's `vault_fs`, whose `contract_tests.rs` runs the Windows fallback everywhere. github#48: a Windows-only missing-parent error broke every sync cycle from v1.6.1.

## Verification

Note identity, collision resolution or link rewriting reaches the sync protocol: also run `just test-cross-platform` (not in `just check`).
