---
name: test-audit
description: "Invoke whenever writing, changing, reviewing, or sweeping tests. Authoring gate for new tests plus audit workflow for low-value, implementation-coupled, or duplicative tests and the test-only production seams they demand."
---

# Test Audit

Authoring mode gates every new or changed test. Audit mode sweeps tests that re-assert source,
duplicate stronger proof, couple to implementation, or keep test-only production seams alive;
optimize for confidence, not deletion count. Campaign mode reviews every test in a scope against a
ledger: read [CAMPAIGN.md](CAMPAIGN.md) first.

## Authoring gate

Before adding any test, answer four questions; a missing answer means do not
add it yet:

1. What observable behavior, invariant, or independent contract does it protect?
2. What credible regression makes it fail?
3. Why does existing coverage not already catch that failure? Each contract has
   one primary test owner at the strongest boundary; another layer needs its
   own distinct risk, such as a transport or lifecycle failure the owner cannot
   reach. Prefer extending a table-driven case or shared fixture over a
   near-duplicate test; consolidate duplicated setup in the same change.
4. Does it need a production seam (export, flag, wrapper, injection hook) that no
   production caller needs? If yes, move the test to the real boundary instead.

Then check the test against every [junk pattern](#junk-patterns); a match fails
the gate unless the [retention bar](#retention-bar) names the contract it
independently guards. A test that would break under behavior-preserving
refactoring is asserting implementation, not behavior; rewrite it at the
owning boundary before landing it.

A regression test must fail on the pre-fix code for the intended reason; one that never failed
proves the mock, not the fix. One regression at the owner boundary covers the bug; do not replay it
at every layer it crosses.

## Junk patterns

The shared checklist for both modes: the authoring gate rejects a new test that
matches one, and audits hunt for existing tests that do.

- assertion-free coverage probes;
- self-comparisons and identity copiers;
- copied fixtures, inventories, manifests, or export lists;
- exact source, import, or string greps;
- private predicate or call-shape tests duplicated at real boundaries;
- duplicate invocations of the same contract;
- per-shell replays of a shared helper (a TS, Swift, or Kotlin test re-proving a
  Rust rule the FFI already projects);
- tests whose only purpose is preserving test-only exports, globals, or wrappers;
- dead production code whose only callers are tests;
- expected values produced by the helper or renderer under test;
- mocks that implement the asserted behavior, or one identical mock standing in
  for different APIs;
- fixtures that supply the receipt, admission, or callback ordering the owner
  should produce, or persistence asserted against a store the path never writes;
- capability tests that restate declared flags instead of exercising the
  delivery or acknowledgment the flag promises;
- negative controls that pass for an unrelated reason, such as a denial from a
  different guard or a rejection the production path never reaches;
- names or fixtures that promise more than the input exercises, such as a
  "retires the window" test asserting the window was not cleared.

## Audit

Read-only discovery first, evidence before editing; prefer a few high-confidence candidates over a
speculative inventory. Before judging one, read the full test and its production owner, callers,
overlapping tests, CI routing (`.gitlab-ci.yml`, `package.json` scripts, justfile) and history; for
dependency-backed behavior read the dependency's source. Broad scope: parallel lanes (Rust crates,
TS/Svelte and editor, native shells, scripts and tooling, a cross-cutting pattern sweep). An
existing test that must change for behavior-preserving reorganization is suspect, not automatically
deletable.

### Retention bar

Keep a test that independently enforces a public API, bridge, protocol, config, migration, storage,
security, platform, default, sync-payload, cross-language golden (`tests/conformance/`), package,
release or architecture contract, plus: call ordering when observable; regressions with a credible
failure mode; source inspection when it is the cheapest guard that fails on a contract change (key,
byte, path) and survives an identifier-only refactor. A retained test that fails on the baseline is
a possible product bug: reproduce and repair the owner. Static or slow is not a deletion reason.
Hand-reviewed goldens are never edited or deleted to make a run green.

### Candidate evidence

Before deleting, record: exact test name and location; the failure it can detect; non-test callers
of the seam; the stronger remaining owner-boundary proof (or why none is needed); history and why it
exists; the production or support deletion it unlocks; risk and the focused validation command.

### Edit shape

One coherent owner-boundary batch. Delete obsolete test-only exports, globals, wrappers and dead
production paths instead of keeping aliases; move retained regressions to their owners; fold repeated
dependency assertions into one generic contract; prefer net-negative production LOC; no replacement
tests restating the implementation. A deleted test that a justfile recipe or CI job names is removed
from that list in the same commit. Never edit source or tests while a run is in progress. Land one
MR at a time and only when authorized; then refresh from main and rediscover. Validate with the
owner's tests (`just test-unit <filter>`, `cargo test -p <crate>`), `git diff --check`, then the
AGENTS.md §7 chain and `/code-review` on the final diff. Report production vs test LOC separately.
