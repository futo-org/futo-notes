---
name: rewrite-from-contract
description: Rebuild tangled or AI-generated-looking code, one function up to a subsystem, from its observable behavioral contract, preserving external behavior and discarding accidental architecture; optionally prunes the contract first (human-gated). Use for "deslop", "rewrite this subsystem from scratch", "do this like the sync rewrite", "features I'd be OK dropping". Not for bug fixes or small cleanups (/simplify).
disable-model-invocation: true
---

# Rewrite From Contract

Replace accidental architecture without weakening product behavior. High-fidelity external tests are
the executable contract; legacy internal tests are evidence to translate, not private APIs to keep.

Proven twice: `docs/learnings/sync-rewrite.md` (8,519-line Rust orchestrator to a 4-file crate) and
`docs/learnings/notes-shell-session-sync-rewrite.md` (desktop shell/session/sync owners). Read the
one nearest your layer first. Repo suites, isolation and constraints: `references/futo-notes.md`;
ledger and MR templates: `references/templates.md`.

## Rules

1. Fresh worktree from current main (`just wt new`); never a dirty checkout. (Function/module scope:
   a branch in a verified-clean primary checkout is fine.)
2. Establish the behavioral baseline before deleting production code: run the highest-fidelity suites
   and record commands and exact pass counts.
3. Translate every removed internal test into a plain-English promise with a disposition.
4. Preserve external behavior, safety invariants and public interfaces, not private planners,
   adapters, mocks, class boundaries or file layout.
5. Never adopt an old or experimental implementation wholesale; it is evidence only.
6. Fix failures as shared ownership rules, not scenario-specific or platform-shell patches.
7. Rebase onto current main and rerun the complete external gate before publishing.
8. Never accept against a user's demo or production service: isolated port, database and data dir
   (`just qa-server` + `FUTO_NOTES_DATA_DIR`).

## Mode

"Where next?" is discovery only: a ranked recommendation with a concrete boundary, no implementation.
"Rewrite/do it" runs through implementation, verification and MR when authorized. "Diagnose/review"
reports evidence. **Pruning (Phase 4) runs only when the requester explicitly said behavior may be
dropped**; never infer permission from the goal of reducing code.

Scope scales ceremony, not process: one function or module keeps its ledger inline in the report; a
crate or subsystem gets a fresh worktree, full acceptance suites including real-service/E2E, the
ledger in the MR and durable lessons in `docs/learnings/`; a whole codebase is never big-bang:
decompose into subsystem-sized runs sequenced by dependency, one MR each.

## Phase 1: find the boundary

Run `scripts/audit_repo.sh [repo] [git-since]` for a read-only inventory, then inspect candidates.
Score accidental complexity (giant owners, duplicated policy, callback graphs, global mutable state,
catch-and-ignore, repeated adapters), churn (the same bug class returning), ownership confusion (one
lifecycle assembled in several shells), contract strength, payoff (deletable code) and risk (data
loss, unobserved behavior). Prefer high complexity with a strong external contract; a big file
without one is a test-creation project first. Define the cut line: remaining observable API, replaceable
modules, consumers that must compile unchanged, out-of-scope neighbors, the suites that decide
success. Report evidence: source lines, churn, test counts, the ownership pattern, why the runner-up
is weaker.

## Phase 2: extract the contract

Inventory separately: (1) external contract (real-service tests, E2E, cross-platform flows, protocol
tests, goldens, specs); (2) safety invariants (crash windows, cursor/watermark rules, path
containment, atomicity, encryption, concurrency, data preservation); (3) legacy internal tests;
(4) implicit behaviors none of those capture, since a from-scratch rebuild silently drops what no
spec or happy-path test covers. Grep the OLD code for four classes:

- **Process lifecycle**: `relaunch()` vs `window.location.reload()`; a webview reload does not rebind
  Rust-held resources (watchers, DB handles), only a restart does.
- **Platform glue**: Linux/portal events and optional arguments a new caller can silently omit
  (TypeScript will not flag a dropped optional argument).
- **Dev-only affordances**: every `import.meta.env.DEV` branch.
- **Error paths**: every `catch`; a dropped one becomes an unhandled rejection or a lost user signal.

Fold survivors into the contract as explicit rows; ledger any deliberate drop.

Write one promise per legacy test and classify it: **Fast** (durable invariant, small test on the
new design), **Acceptance** (covered better at a real boundary), **Core** (owned by a lower-level
component), **Obsolete** (retired policy), **Follow-up** (lacks a fault-injection seam). Keep the old
test name so completeness is checkable, and verify ledger rows equal removed tests
(`references/templates.md`, including its classification pitfalls). Do not port test code first; it
recreates the old architecture.

## Phase 3: prune the contract (opt-in, human-gated)

Pruning shrinks the specification, which is where the compounding wins are, and is a product
decision. Build a triage table over `docs/spec/<area>.md` lines plus observable behavior the spec
missed: behavior (spec ref) | evidence of value (platform coverage, Gap notes, churn, tests, real
use) | carrying cost (LOC, state, per-platform work, test burden) | keep / simplify / drop | rationale.
Propose drop or simplify only where cost is real; do not pad the list or omit a costly behavior.

**Hard gate: present the table and stop.** Only the human approves drops, item by item; a subagent
that cannot ask returns the table as its deliverable. Silence is keep. Safety invariants and AGENTS.md
CRITICAL items are never rows. For each approved drop: update the spec line in the same change (M19),
delete its tests FIRST and rerun the gate so the baseline is the pruned contract, ledger the tests as
**Dropped** citing the approval, and list it in the MR's "Dropped behaviors" section (old spec line,
approver).

## Phase 4: design the smallest replacement

Ask "who may decide?", not "component or helper?" (the shell rewrite's boundary: who may decide
whether the open draft is clean, and who may replace or close it). One owner per state, lifecycle and
mutation sequence; a shared center with thin platform projections; pure decisions apart from I/O;
explicit transitions; atomic or recoverable destructive ops; no forwarding layers or parallel
old/new code after consumers move; test seams on durable behavior, not private call order. State
what will be deleted: a proposal that mostly moves code into more files is not the rewrite.

Proportionality: every production line added must be justified by the contract; test seams must not
outnumber the concepts they test. If the scope is already lean, say so and deliver a proportionate
change or none. Prototypes discover requirements and failure modes; reject them if they recreate
comparable complexity.

## Phase 5: implement and verify

Center-out: the real protocol or pure semantic center, minimal persistence and crash recovery, move
all consumers to the new owner, collapse adapters to projections, delete obsolete modules, add the
translated fast tests. On a full-stack failure describe the observable mismatch, find the missing
ownership rule, fix it at the lowest correct boundary, and add a focused regression only if the
external suite cannot localize it. Never soften assertions, add sleeps, or keep a dead abstraction
for green. Expect the ledger audit to find real bugs in the OLD code (the sync audit found three
data-safety gaps): fix and name them.

Verify in layers: format/static, new fast tests, the full subsystem, every direct consumer, real-service
tests, E2E/cross-platform/oracle suites, strict lint, clean diff; then rebase on main and repeat.
A modify/delete conflict on a deliberately removed module normally stays deleted. Report exact pass
counts, and check the vacuous-green case: the default test command must execute a nonzero number of
tests (a sync-rewrite draft failed review on a passing run of 0).

**Parity sweep (ask the requester first; cheap, repeatedly catches dropped behavior).**
`git diff <merge-base>...HEAD -- <paths> | grep -E '^-.*(catch|relaunch|import\.meta\.env\.DEV)'`:
each removed hit is a regression to restore or a deliberate drop to ledger; re-read helpers whose
optional argument callers stopped passing. Delete added comments that restate code.

## Phase 6: measure and publish

Report production and test lines separately and never count deleted tests as code reduction (if the
honest number is 32%, say 32%), plus modules and concepts removed, preserved APIs and consumers,
coverage counts, follow-ups, intentional behavior changes, and approved drops. Reconsider if the
replacement is similarly large, has similarly giant owners, or needs adapters for the old private
architecture. When authorized: intentional commits, push, MR with the full writeup in the
description (`references/templates.md`), including ledger, verification matrix and approvals. Commit
a short `docs/learnings/` note only for durable lessons; extend an existing one.

## Stop and ask

No executable external contract; a product decision missing from specs/tests (in pruning mode make it
a triage row); a safety-critical failure mode that cannot be observed or injected; missing
infrastructure or credentials; scope drifting to a different system; anything on AGENTS.md's stop-and-ask list
stop-and-ask list. Do not stop merely because it is large: add coverage, narrow the boundary, or
iterate while the external contract stays authoritative.
