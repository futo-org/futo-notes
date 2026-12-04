---
name: verify-specs
description: Run docs/spec/ as stories against the real apps: a parallel QA sweep across desktop, iOS, Android and cross-client sync, resumable after session-limit deaths. Use for "verify specs", "spec pass", "/verify-specs [scope]". Bare run = full spec; a scope phrase narrows to what the diff touched; "release smoke" adds a baseline checklist and ends GO / NO GO.
disable-model-invocation: true
---

# Verify Specs

The device-driven behavioral pass over `docs/spec/` (not `just check`, the static chain). Modes:

- **Full run** (no scope): every area file in `docs/spec/` (not `README.md`/`AGENTS.md`; a split area's
  section files under `docs/spec/<area>/` included) x every platform + the sync mesh. Topology and
  limits: `references/full-run.md`.
- **Scoped run** ("since the last tagged release", "just the editor", "what changed on this branch"):
  map the diff to surfaces and platforms per `references/scoping.md`.
- **Release smoke** ("release smoke", "pre-release QA"): a scoped run since the last tag with a
  `changes` brief per leg, plus per-platform smoke legs and at least a mesh round-trip; ends GO / NO GO.
  `references/release-smoke.md` owns its legs and report.

Provisioning, isolation, evidence, verdict format and teardown: `.claude/skills/verify/references/session.md`.

## Step 1: scope

`LAST_TAG=$(git describe --tags --abbrev=0 --exclude '*-*')` (skips prerelease tags; a hotfix tagged
on a `release/*` branch is not an ancestor of main, so this lands on the main-line release it was cut
from, the right base for "what ships next"; say so). Full run: all surfaces, platforms this OS
supports (Darwin: desktop+iOS+Android; Linux: desktop+Android) plus the mesh. Scoped: diff
`"$LAST_TAG"..HEAD` or the named range. Report the derived scope to the user before provisioning.

## Step 2: provision inline, once

Worktrees, `just qa-claim`, pre-build and `just qa-server` happen inline before the Workflow
(workflow scripts have no git/shell/fs access). Pre-build all apps before fan-out and never
schedule more device-backed legs on a platform than devices claimed.

**Editor dedup.** All three apps edit through the same Rust engine (`crates/futo-notes-editor`), so
the commands, markdown rules and selection logic in `docs/spec/editor/portable-core/` get one full
sweep, on the desktop leg. Each app draws the editor itself, so set each iOS/Android editor leg's
`focus` to: rendering and decorations, editor-session round-trips, toolbar actions, keyboard/IME
(insets, scroll-during-IME), tap/selection/focus handoff, image insertion, safe areas, plus every
editor story tagged (mobile), (iOS) or (Android). Does not apply to `list`/`nav`/`search`/`settings`/
`tabs`: those are native per platform and are swept on each.

**Durable manifest.** Write `test-screenshots/verify-specs/run.json` (gitignored; survives a session
death) before launching:

```jsonc
{ "runNote": "full run @ HEAD", "effort": { "sweep": "medium", "verify": "high" },
  "legs": [ { "id": "A-ios", "platform": "ios", "surfaces": ["editor","app"], "idPrefix": "ed",
              "worktree": "/abs/path", "device": "iOS sim <udid>", "deviceEnv": "export SIM=<udid>",
              "focus": "…", "ledger": "/abs/path/in/that/worktree/test-screenshots/A-ios-ledger.md" },
            { "id": "mesh", "platform": "sync-mesh", "surfaces": ["sync"], "worktree": "/abs/main",
              "serverUrl": "http://127.0.0.1:31NN", "password": "testing123", "ledger": "…" } ] }
```

Ledger paths are absolute and inside the leg's own worktree (where the agent runs and a resume
looks). Optional leg fields: `focus` (cover exactly these flows and stop; use on a resume or
post-fix re-check, not a first sweep), `changes` (behavior changes on the leg's surfaces, exercised
first and adversarially), `model` (sweep model, default `sonnet`; drop to `claude-haiku-5-5` only for
a `focus`-narrowed smoke leg, since verification only re-checks FAILs and never catches a weaker
sweeper's false PASS).

## Step 3: fan out

`Workflow({ scriptPath: ".claude/skills/verify-specs/workflow.js", args: <run.json as a JSON value, not a string> })`.
`workflow.js` owns the agent type, model, effort and the sweep/verify pipeline; keep the sweep at
medium (at low, legs stop after ~8 stories and log "not run (budget)", which is no basis for a
verdict; a ledger full of "not run" means re-run the leg). Capture the returned `runId` into
`run.json`: it is the resume handle.

## Step 4: resume after a death (expect one; 8-9 concurrent legs burn ~2.5M tokens/hour)

1. Ledgers are ground truth: each leg appends a verdict the instant it is decided and resumes from an
   existing ledger.
2. Within a session, re-invoke the Workflow with **identical args** plus `resumeFromRunId`; completed
   legs return from cache, in-flight ones read their ledgers. Read `<transcriptDir>/journal.jsonl`
   before assuming a cached leg was empty.
3. On (re)entry check `test-screenshots/verify-specs/run.json` FIRST. If it has a `runId`, do NOT
   re-provision (that thrashes the device pool): `just qa-status` confirms claims, then resume.

A leg returning `needsResume` died before structured output; its ledger holds partial verdicts, so
resume just that leg. Launch big waves right after a limit reset and size to the budget.

## Step 5: report and tear down

Per leg a verdict table (story id, spec line, verdict, evidence) from its ledger. **Confirmed FAILs**
(upheld by the high-effort pass) with spec quote vs actual vs repro. **Overturned** FAILs as
false-alarm lines (recurrence means the sweep is trigger-happy on that surface). **BLOCKED**
(environment cannot exercise it: no sync-server package route, Linux iOS) is not FAIL. A new
divergence goes to `/spec-sync` as a `> **Gap:**`; a regression against verified behavior is a bug,
not a silent patch. Teardown per the session protocol; keep `run.json` until the user is done.
Report actual tokens and wall clock (a failure costs more than a pass).
