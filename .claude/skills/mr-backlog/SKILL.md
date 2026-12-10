---
name: mr-backlog
description: Work down a backlog of open merge requests: review each, address or comment on findings, resolve conflicts, land in dependency order. Use for "work through the MR backlog", "get these merged or closed", "address the review comments on my open MRs". Not device QA (/mr-qa) or one deep review (/slow-review).
allowed-tools: Bash, Read, Edit, Write, Grep, Glob, Agent, SendMessage
disable-model-invocation: true
---

# MR backlog burndown

Goal for every MR in scope: **merged, or closed with a reason.** "Reviewed and still open" is not
an outcome. Verdicts: ship / ship-after-fixes / no-ship. Review, fix, comment, rebase and push are
fine unprompted; **merging or closing needs explicit authorization in this session** ("keep going"
is not it). Recommend closing with evidence (`main already has this: git show <sha>`); never close
another author's MR, put the recommendation in a comment.

## 1. Enumerate and read the thread

`just mr-status` lists open MRs oldest first. Skip drafts unless asked. Per MR pull
`detailed_merge_status`, `has_conflicts` and the comments, then bucket: unaddressed review comments
-> address; no review -> review. Above ~10 MRs work in waves of ~five and re-list between waves.

Keep a one-line-per-MR ledger (iid, author, verdict, what changed, merged/open) in
`test-screenshots/mr-backlog/run.md` (gitignored), updated the moment a verdict is known. A
ten-MR pass does not fit in one context; the ledger lets a fresh session resume.

Read the whole thread in order before a verdict, via `/merge_requests/<iid>/discussions` (it
groups replies):

- Reviews here are mostly plain top-level comments, which are not resolvable, so "unresolved"
  means nothing was clicked. Decide "addressed" by reading the current code, not replies.
- System notes date force-pushes and retargets: a review older than the last force-push may be
  stale; a changed target means someone stacked it.
- One comment can hold many findings. Enumerate them; fixing three of four silently is the usual failure.
- A numbered design essay is context, not a checklist.
- Your own old comments age: re-read them after main moves and correct in place.

## 2. Route by author

Someone else's MR: rebasing, resolving conflicts, regenerating generated files and retargeting are
fine (`--force-with-lease`); say in a comment what you rebased and resolved. Do not write their fix:
findings go in a review comment. If a conflict needs a judgment about their behavior, ask there.
The requesting user's own MR: fix on the branch. If an MR gains commits mid-review, re-diff against
the new head before commenting or merging.

## 3. Review

Small mechanical MRs: inline. Substantive ones: one read-only review subagent each, in parallel,
told to be skeptical of the MR's claims. Bound the report: verdict line, at most ~8 defects of one to
three sentences with `file:line`, commands run with result lines; no diffs, contents or narrative
(a named agent can be resumed with `SendMessage`). Then verify every load-bearing claim yourself with
a targeted `git show` or test run; your reproduced evidence wins, and what you cannot settle goes in
the report as unresolved. Ask explicitly for: description stale? (M17) same bug in sibling files?
(M11) a path reporting success while doing nothing? (M8) hand-edited generated file? (M19) behavior
change without `docs/spec/`? a test-only MR leaving a discovered defect unfixed and untracked?

Check the branch against current main, not the merge base: three-dot diff shows a fix main already
landed independently. Confirm with `git show origin/main:<path> | grep -n <thing>`; drop such hunks
in the rebase and say why.

An MR recording a spec Gap from "the tool showed nothing" is suspect: check the spec and source
first (M21). One closing a gap needs evidence a tool exercised the thing.

## 4. Fix and conflicts

Own MRs: one worktree per MR (`just wt new`), small per-concern commits naming the finding, push
`--force-with-lease`; bigger fix sets go to a fixer subagent. Generated files
(`ToolbarSpec.*`, `TitleSpec.*`, bindings): take either side and regenerate, never hand-merge (M8).
AGENTS.md or spec prose: taking "ours" silently reverts corrections that landed while the branch
sat; diff main since the merge base and hand-carry each change.

## 5. Order and stack

State the merge order and reason before merging. Shapes seen: one MR deletes prose another corrects
(land the correction first, carry the fact to wherever the deleter moved it, often
`drift-registry.json`); one deletes a file another edits (land first or close, say which); several
edit the same allowlist or drift entry (sequence, re-run the gate after each).

If B will conflict with A once A merges and both are the requesting user's, rebase B onto A's branch
and retarget it (`PUT merge_requests/<B>?target_branch=<A-branch>`); for a colleague's, suggest it
in a comment. After A merges retarget B to main and verify
`git merge-tree --write-tree --messages origin/main origin/<B> | grep CONFLICT || echo clean`.

Before blaming a stacked MR's failing check, assert its base is fresh:
`git merge-base --is-ancestor origin/<target_branch> origin/<source_branch>`. If not, its failures
are not attributable to its diff (!204/!205 on a stale !203 cost a multi-hour hunt); rebase and re-run
first. Stacked MRs only; against main it fires for every merely-behind MR.

## 6. Merge, one at a time

Per MR: re-check `detailed_merge_status` (it flips to `checking` briefly after main moves: poll);
run the **whole** gate in its worktree on the current head, `just check` (a subset like
`check:arch-gate:portable` omits `toolbar-spec-check`/`title-spec-check`; hand-picked gates are how
a branch is called green and then reddens main). An MR pipeline runs only the short checks (unit tests,
and the Rust and catalog suites when touched), so this is the only check of everything else before
merging. Merge, re-fetch main, re-verify the next. Finally `just check` on merged main and
report the real result. Assume suites can have side effects; if a live message went out, say so and
clean up.

## Comment style (someone else's MR)

Plain language, engineer to engineer. Lead with the verdict, say what you verified, `file:line` for
every defect, blockers separate from nice-to-haves, follow-ups named rather than padding the MR. If
a conflict appears later, say how to resolve it safely.

## Reporting

Per MR: verdict, verified evidence (real command output), defects, what you changed. Then merge
order and reasoning. Corrections go first (an MR called green that then failed main). Finish with
what is open and who owns it. Never poll in a loop that prints every tick; print on transition. Low
on room: finish the MR in hand, write the ledger, say which remain.
