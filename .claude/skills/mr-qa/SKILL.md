---
name: mr-qa
description: Parallel QA of one or more merge requests across desktop/iOS/Android, including cross-client sync; ends in SHIP/NO SHIP per MR and merges the SHIPs. Use for "test MR !123", "QA these MRs", or a full spec pass.
disable-model-invocation: true
---

# MR QA

One MR = one worktree = one leg = one isolated stack (own pooled devices, sync server, database).
Provisioning, safety, evidence, ledgers and teardown: `.claude/skills/verify/references/session.md`
(include that path in every leg brief; MR defect capture is `evidence.md` beside it).

## Parallelism floor

**One `app-qa` leg per (non-draft MR x platform), all launched concurrently.** A pass over nine MRs
that spawned two agents failed even if its verdicts were right: nothing fresh looked at the rest.
Only drafts and static-only MRs (docs, CI config, no runtime code) are exempt; those get
`just check` in their worktree plus a review against docs/rules.md M11-M16, no device legs. A merge
request pipeline runs only the short checks, so most of a CI change first runs on main: confirm
there that its job ran and passed.

Give each leg one MR on one platform, pinned to Sonnet. Two MRs in one agent misattributed one MR's
failure to the other, and a session-limit death then costs one leg, not the pass. Hand fixes to
`fixer` with `model: "sonnet"` (its frontmatter pins Opus); Opus only after a Sonnet attempt failed.

The orchestrator routes, briefs, watches, adjudicates and merges. It never runs a leg, adjudicates
from its own reading of a diff, or works in the main checkout. Everything tool-heavy (CI log
tallies, conflict resolution, builds, device QA, fixes, the land loop, teardown) goes to a Sonnet
subagent that reports verdict, SHAs, counts and evidence paths, never raw logs; one pass reached
414k orchestrator tokens and its final judgment was worse for it. Restart a long-lived subagent
with a narrow brief and its ledger.

## The set

`just mr-status` lists open MRs oldest first. Work oldest to newest (most drifted, longest waiting;
landing them first shrinks what younger ones rebase over), skip drafts but name them in the report,
honor a user-named list, and re-query at the start of every pass. Order governs start sequence,
not serialization.

Probe host capability first: `xcrun` (absent on Linux), `adb devices` + `just qa-status`; from
Linux try Justin's Mac over Tailscale (`ssh -o ConnectTimeout=5 … 'xcrun -f xcodebuild'`) before
writing iOS off. State impossible coverage per MR; never drop it silently.

## Per MR

1. Static gate across all worktrees first: `tsc --noEmit` plus the MR's targeted unit tests.
2. `just wt new mr-<iid> --base origin/<branch>` (sibling checkout, deps installed).
3. Claim devices and pre-build before spawning any agent, per the session protocol.
4. Spawn the legs. Brief: worktree path, claimed device ids, server port/password, diff summary
   mapped to spec surfaces, that apps are pre-built, the session protocol, and any carried-over
   ledger with what it does and does not settle.
5. Launch the Codex review alongside, never blocking.
6. Monitor: an idle notification means either a long cold build or a dead agent. Check for a live
   build process for that worktree plus ledger movement. Idle with neither: re-engage once with
   `SendMessage`; on a second stall take over the remaining checks yourself (the leg leaves its
   apps and qa-server running).
7. Aggregate one verdict table per MR (evidence paths, FAILs quoting the spec, the Codex line, any
   cross-MR isolation collision, which is a bug in the isolation layer: report it loudly).
8. Verdict and merge (below), then teardown.

## Codex review: one pass, reviewer only

A second model reads each diff adversarially for what device QA cannot see (error path, race, data
loss). One read: no re-review after fixes, never writes code; findings needing a fix go to `fixer`.

```bash
model=$(codex debug models | jq -r '.models[].slug' | grep -E '^gpt-[0-9.]+-sol$' | sort -V | tail -1)
cd <worktree>
timeout 1200 codex exec -m "$model" -c model_reasoning_effort=high -s read-only --ephemeral \
  -o "<scratchpad>/codex-mr-<iid>.md" \
  "Adversarially review this merge request: \`git diff origin/<target>...HEAD\`. \
You are a reviewer only — do not edit files. Report only defects that would \
break behavior, lose or corrupt user data, or open a security hole, each as \
HIGH|MEDIUM | file:line | one-sentence failure scenario. No style, naming, \
or nitpicks. If nothing qualifies, reply exactly: NO BLOCKERS" </dev/null >/dev/null 2>&1
```

Plain `exec` because `codex exec review --base` rejects a custom prompt. Non-interactive `exec` has
stalled forever after a successful command (last log line `collab: Wait`), so it is bounded: a run
the timeout ends is a Codex that could not run (stock macOS: `gtimeout`). Run in the background and
read only the `-o` file. Triage each finding once by reading the cited code: HIGH confirmed is a
QA FAIL (fix, or NO SHIP); HIGH not real is dismissed with a one-line reason; MEDIUM is listed and
mentioned in a NO SHIP's MR comment but does not gate. The report carries one line per MR:
`Codex (<model>): NO BLOCKERS` or the triaged findings; if Codex could not run, say so (that alone
is not NO SHIP).

## SHIP / NO SHIP, and merging is part of it

Every MR gets an explicit verdict; insufficient evidence is **NO SHIP (insufficient coverage)**
naming the blocked leg. A SHIP is merged without asking: a pass ending in `SHIP` with an unmerged
MR is unfinished. Merge oldest first, one at a time, re-checking the next MR's mergeability after
each (landing one has put a younger one into a content conflict the same afternoon).

SHIP requires all of:

- No unexplained FAIL: fixed on the branch and the fix re-driven, or shown pre-existing on main or
  a broken gate with evidence (tally below).
- Every leg passed on the head sha being merged. A mid-QA fix voids earlier passes on every platform
  it touches; unit tests do not stand in for the re-drive (!407 merged after a fresh-iOS fix iOS
  never re-ran).
- No confirmed HIGH Codex finding unfixed.
- Coverage matched the diff: an `apps/ios` MR whose iOS leg was impossible is NO SHIP.
- GitLab can merge it: no conflicts, no unresolved threads, not a draft.
- `just check` passes in its worktree on that head sha (an MR pipeline runs only the short
  checks).

**The only permitted holds** are AGENTS.md's stop-and-ask list (keys, trust boundary, CRITICAL
guards, publishing, sync payload or `AppState` schema). Report those as **SHIP (needs your merge)**
and leave them open. Nothing else is a hold: not an unrelated incident, an unfinished sibling leg
on another MR, or general caution. Ask whether it bears on whether this MR behaves correctly. (An MR
with nine passing stories was held because a different leg leaked keystrokes into the real vault.)

For a NO SHIP say what would flip it. Hand fixable ones to `fixer` if the user asked for fixes;
otherwise leave the finding as an MR comment.

## Attributing a red CI job

An MR pipeline runs only the short checks, so most red CI shows on main after a merge or in a
release pipeline. "Probably infra" and "it went red
after this merge" are both not evidence: tally the failing scenario across recent main pipelines
(`glab api "projects/futo-notes%2Ffuto-notes/pipelines?per_page=50"`). The same assertion failing
across merges that did not touch it is a broken gate or flake; failing first on one merge and on
every push after it is that merge. A merge with zero runtime code cannot break a runtime assertion,
so a failure there proves the gate (two consecutive failures made it conclusive). Write the tally
into the report, report a broken gate as its own finding, and never loosen it to get green (M15).

## Teardown

At the end of every pass remove every `mr-*` worktree, including earlier passes' and
`mr-<iid>-main` comparison ones (stale passes once left 110 GB and filled the disk), and their
local `qa/mr-*` branches, following docs/rules.md §5 (`just qa-release`, `git worktree remove`; `just wt
list` shows what exists). First rescue work that exists nowhere else: uncommitted tracked changes
(`git -C <wt> status --porcelain -uno`) and commits on no remote (`git -C <wt> log HEAD --not
--remotes`; rebased branches carry the same commits under new SHAs, so compare with `git cherry`).
An un-upstreamed `.papercuts.jsonl` line goes into a commit. Only the user's explicit "keep it for
iteration" overrides this.

## Scope and cost

MR-scoped by default: map the diff to `docs/spec/<surface>.md` plus the cross-client sync smoke when
it touches sync, the shared Rust core or the editor. Stagger builds past ~3 fresh worktrees (RAM/CPU
during cold builds is the ceiling). Budget pressure makes legs cheaper (narrower scope, carried
ledger, Sonnet), never fewer. A **full spec pass** (only when asked, 5-10x cost) uses the
[full-run topology](../verify-specs/references/full-run.md), never sequential legs.
