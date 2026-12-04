# AGENTS.md — futo-notes-model

The note domain's deterministic rules. **It never touches a user's note tree** — no `std::fs`, no vault paths; durable behavior belongs to `futo-notes-store`, primitives to `futo-notes-core` (re-exported, not re-ported).

Titles, tags, previews and images have a conformance-locked TS mirror in `packages/editor/`: a Rust-only edit that passes `cargo test` is not verified; follow `packages/editor/AGENTS.md`. Wikilink rules have no TS copy (`crates/futo-notes-wikilinks/AGENTS.md`). `examples/title_rule_oracle.rs` is the differential's Rust side: keep its stdin/stdout protocol stable.
