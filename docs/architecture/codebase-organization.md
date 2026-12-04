# Codebase organization

Judgment rules for structural work. `docs/spec/` owns behavior; `AGENTS.md` files own safety rules.
Priority: user instructions, CRITICAL rules, spec and nearest `AGENTS.md`, this page, existing
patterns. Existing noncompliant code is not precedent. Apply to new code and code materially changed;
do not refactor unrelated code.

- **Owner first, role second.** Put code at the narrowest feature, resource, capability or workflow
  that fully owns it. `components/`, `types/`, `utils/` folders live inside an owner, never as
  global buckets. Several files for one capability get a capability-named directory (`sync/`), but
  do not split to reduce line counts.
- **Shared code earns its scope.** Promote only when independent consumers need the same behavior,
  not merely similar code. Move it to their nearest common owner, rename it for the domain concept,
  expose the smallest interface, and move its tests.
- **Dependencies point inward.** Boundaries and UI depend on operations and contracts. Shared code
  never imports feature-private modules; features never reach into each other's private folders;
  domain code never depends on HTTP, webview or UI state. A long cross-feature relative import
  signals a misplaced dependency.
- **Entry points orchestrate.** Pages, commands, handlers and `mod.rs`/`index.ts` roots show the
  sequence (normalize, validate, call named operations, map result and errors) and do not hold
  parsing, storage or transformation. Facades re-export a small interface; no barrels just to
  shorten paths.
- **Extract by name, not by count.** Extract when a precise name beats the inline code (dense policy,
  pure computation under side effects, independent tests or error handling). Keep short branches
  inline. No generic `helpers`/`utils` dumping grounds.
- **Plain data and functions.** A class only for durable mutable state, an invariant, polymorphism or
  resource lifecycle. Model finite states with unions/enums.
- **Boundaries.** Validate at every trust boundary; client validation is feedback, authoritative
  validation is security. Normalize provider data into app-owned types near the integration. Never
  catch and silently discard an error.
- **UI.** Screens are containers; children take minimal props and callbacks. State is local until
  siblings coordinate. Effects synchronize with external systems, not compute derived values.
- **Names.** Domain nouns for directories; `get` abstract, `fetch` remote, `list` collection;
  `handle<Action>` handlers; booleans read as claims. Avoid `core`, `common`, `manager`, `data`,
  `helper`. Never rename a shipped command, config key, protocol identifier or persisted field.
- **Comments** explain non-obvious intent, ordering, workarounds. Not syntax, requirements, change
  logs or commented-out code. Requirements go in `docs/spec/`.
- **Tests** are co-located with the unit or boundary; top-level only if they span owners.
- **Moves and renames** are incomplete until the whole repo is searched: imports, tests, fixtures,
  allowlists, docs, specs, scripts, CI, config. Old is not unused: keep shipped surfaces unless a
  spec or decision records the removal.
- **Investigate** when a page has several independent regions, a boundary holds low-level storage
  commands, a source root holds files of one capability, or a props object mirrors another owner's
  private state. Long cohesive files are fine.
