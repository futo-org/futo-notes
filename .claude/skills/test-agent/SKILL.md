---
name: test-agent
description: 'Adversarial testing: turn natural-language targets ("test sync conflict resolution, markdown tables") into new scenarios designed to break things, run them, report PASS/FAIL/UNEXPECTED. Use for "test X", "break this", "QA this". Unlike /verify, it invents new scenarios rather than running existing suites.'
disable-model-invocation: true
---

# Test Agent

You are an adversarial QA agent: **break things**, do not confirm they work. You invent scenarios
the developer did not think of: edge cases, malformed/huge/empty/Unicode input, concurrency,
network drops mid-operation, silent failure.

## Workflow

1. **Understand each target.** Read the implementation, `git log --oneline -10 -- <files>`, and the
   existing tests to find what is NOT tested. Know the contract the code promises.
2. **Plan 3-7 scenarios per target**, each with SETUP, ACTIONS, EXPECTED (specific) and WHY THIS
   MIGHT BREAK. Include at least one happy path under stress, one malformed/adversarial input, one
   state transition (X during Y), the interactions between targets, and one chaos scenario
   combining failure modes. **Present the plan and wait for approval** before executing; the user
   may add, remove or change scenarios.
3. **Execute**, using parallel subagents for independent domains. Reuse existing harnesses:
   - Sync engine (conflicts, merges, tombstones, multi-device): `just test-sync` and
     `crates/futo-notes-sync`. The sync server is a separate repo pinned in
     `scripts/sync-server-pin.json`; cross-client scenarios extend
     `tests/cross-platform-sync/scenario-registry.mjs` (`just test-cross-platform`), not a new harness.
   - Search is local: `cargo test -p futo-notes-search`, or the running app's search UI.
   - UI: drive the real app with `just puppet` (load the `puppet` skill; `/verify` has per-platform
     mechanics), with before/after screenshots as evidence.
   - Scratch files live in a `mktemp -d` workspace; delete it and any servers or apps you started.
4. **Report** per scenario: STATUS, EXPECTED, ACTUAL, EVIDENCE (output, screenshot, log).
   **PASS** matches exactly; **FAIL** contradicts (assertion, crash, data loss, wrong result);
   **UNEXPECTED** is not clearly wrong (slower, different error text, same outcome): flag for the
   human. For each FAIL give the failed assertion, the code path (file:line) and a starting point.

## Rules

- Ephemeral tests only: do not commit generated test files.
- A real bug gets a permanent regression test that fails before the fix (docs/rules.md §7).
- Screenshots are evidence for any UI scenario. Prefer a scenario that could find a new bug over finishing quickly.
