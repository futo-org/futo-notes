---
name: slow-review
description: Multi-agent slow code review: Claude /code-review plus Codex review and adversarial-review on the current diff or a PR, deduped and ranked, then fixes high-severity first. Use for "slow review", "deep review", "triple review", or before merging sync, auth, encryption or migration changes. Not for tiny diffs.
disable-model-invocation: true
---

# Slow Review

Three independent reviewers, dedupe, rank, fix the important ones. Slow is the feature: expect
tangential pre-existing problems and treat them as the point. For a hurry use plain `/code-review`.
Skip for formatting-only diffs and single-line fixes with a regression test.

## 1. Scope

`git fetch origin main --quiet; git diff --stat origin/main...HEAD`, or the PR/branch/range the user
named. Confirm the file list in one sentence; stop if the diff is empty.

## 2. Three independent reviewers

Each sees the diff with no shared context. Track them with TaskCreate. Do the adversarial pass
unless the user says to skip it; it has outsized value.

**A.** Your own `code-review` skill at high effort, in the foreground while B and C run detached.

**B, C: Codex.** The `/codex:*` slash commands are user-only, but you can run the companion script
they wrap:

```bash
COMP="$HOME/.claude/plugins/cache/openai-codex/codex/<ver>/scripts/codex-companion.mjs"  # installed version
node "$COMP" review --wait --base origin/main --scope branch              # B: correctness
node "$COMP" adversarial-review --wait --base origin/main --scope branch  # C: "should we even do this?"
```

Get these wrong and the review silently reviews nothing:
- `--base <ref> --scope branch` is mandatory for committed work; the default scope is the working
  tree, empty if your changes are committed. For uncommitted work omit both.
- Never run raw `codex exec` as a reviewer in a dirty worktree without `--sandbox read-only`: its
  default workspace-write once reverted uncommitted edits and removed an untracked file.
- Launch each with the Bash tool's `run_in_background: true`; a real review can exceed the
  foreground cap. The companion's `--background` flag is ignored by `review`/`adversarial-review`
  (only `task` enqueues). Peek at the output after ~30s for `Thread ready` + `Reviewer started`.
  `node "$COMP" status --all --json` / `result <id>` / `cancel <id>` inspect or cancel.
- Run B and C sequentially: they share one Codex broker and two cold spawns racing on its socket can
  wedge both.
- Never `pkill` Codex processes: killing the shared `app-server-broker.mjs` or `codex app-server`
  orphans jobs and stalls new ones in `phase: starting`. `cancel <job-id>` instead. Last resort:
  kill `app-server-broker.mjs`, delete stale `broker.sock`/`broker.pid`, relaunch.
- "command runner failed to start (`codex-code-mode-host` is missing)" means that helper is not on
  `PATH`. Fix once: `ln -sf "$HOME/.codex/packages/standalone/current/bin/codex-code-mode-host"
  "$HOME/.local/bin/codex-code-mode-host"` (via `current/`, so it survives upgrades). Check the
  runtime with `node "$COMP" setup --json`; `loggedIn: false` with no live app-server is not the problem.

## 3. Dedupe, rank, validate

Collapse near-identical findings and note which reviewers flagged each (3/3 weighs more). Confirm
each in the code yourself; false positives are common, especially from the adversarial pass; say
what you dropped. Severity: **Critical** data loss, security hole, crash, encryption break,
state-corrupting race. **High** wrong behavior on common paths, missing error handling at trust
boundaries, obvious perf regression. **Medium** rare-path bugs, missed edge cases, poor UX, missing
test for risky logic. **Low** style, naming, docs.

Beyond correctness, flag: duplicated logic and abstractions invented before second use,
accessibility, SQL/indexing, missing validation at trust boundaries, and failure modes (network
drop, disk full, malicious peer, sync conflict).

## 4. Punch list before fixing

Show the ranked list (flagged-by per finding) and do not fix until the user picks. Recommend fixing
critical + high, skipping medium + low unless cheap. If the adversarial pass shows a fundamental
design problem and you agree after looking, say "restructure or abandon".

## 5. Fix, re-verify, report

Minimal change per fix, no neighborhood cleanup, a regression test (docs/rules.md §7), a commit per fix
or severity tier. A pre-existing bug the PR did not introduce is a side-quest the user opts into.
Run the owning layer's chain; after substantial changes rerun B with `--base` at the commit before
your fixes. Report: findings by severity (fixed / dropped as false positive / deferred), fixes with
files, pre-existing issues for follow-up, commands run and results, and ship / iterate / abandon.
