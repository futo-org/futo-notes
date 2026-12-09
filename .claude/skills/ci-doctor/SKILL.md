---
name: ci-doctor
description: Diagnose and fix GitLab CI/pipeline failures, and harden .gitlab-ci.yml against this repo's recurring failure classes. Use when the user says "pipeline failed", "CI is red", "the release pipeline failed", "publish:android/publish:ios failed", "check the pipeline", "why didn't the release go out", "harden CI", or before shipping a release ("pre-ship check"). Also load this BEFORE editing .gitlab-ci.yml for any reason — it encodes the hard rules that past pipeline breakage taught.
allowed-tools: Bash, Read, Edit, Grep, Glob
---

# CI Doctor

`.gitlab-ci.yml` is the most-churned file in this repo — CI firefighting is the largest recurring
time cost. This skill turns the historical failure classes into a triage procedure so a red
pipeline costs minutes, not an afternoon of push-and-watch.

The root `.gitlab-ci.yml` holds `default`, `variables`, `workflow`, `stages`, and an `include:`
list; the jobs live in `ci/<group>.yml`. A YAML anchor (`&x`/`*x`) does not resolve across
included files, so a template used from another file goes through `extends:` or `!reference`.
Text checks read the whole pipeline through `scripts/lib/gitlab-ci.mjs`.

Project: `futo-notes/futo-notes` on `gitlab.futo.org`. The curl calls below use `$GITLAB_TOKEN`,
which always works. `glab` is usually also present, but whether it can authenticate is per-machine
and per-shell — see the auth gotcha in `docs/agents/issue-tracker.md` before blaming a read.

## Step 1 — Get the facts (never guess from the commit diff alone)

```bash
API="https://gitlab.futo.org/api/v4/projects/futo-notes%2Ffuto-notes"
H='--header PRIVATE-TOKEN:'"$GITLAB_TOKEN"

# Latest pipelines for a ref (branch or tag)
curl -s $H "$API/pipelines?ref=main&per_page=5" | jq '.[] | {id, status, ref, sha: .sha[0:8], web_url}'

# Jobs in a pipeline — find the failures
curl -s $H "$API/pipelines/<PIPELINE_ID>/jobs?per_page=100" \
  | jq '.[] | select(.status=="failed" or .status=="canceled") | {id, name, stage, status, allow_failure}'

# The job log (the tail is where the truth is)
curl -s $H "$API/jobs/<JOB_ID>/trace" | tail -80
```

`glab ci status` / `glab ci view` work for quick looks; use the raw API when you need job traces.
To wait on a pipeline, run `just ci-wait <pipeline-id|sha|ref>` in the background; never script
your own watch loop.

For pipelines on the current branch, `glab ci list -b <branch>` may parse the branch as a date and
fail. Use the encoded project path through `glab api`:

```bash
BRANCH=$(git branch --show-current)
glab api "projects/futo-notes%2Ffuto-notes/pipelines?ref=$BRANCH"
```

Read the log tail FIRST, then the failing job's `script:` in its `ci/*.yml` file, then the diff of
the commit that broke it (`git log --oneline -5 -- .gitlab-ci.yml ci/`).

## Step 2 — Classify against the known failure taxonomy

Match the symptom before inventing a novel diagnosis. These classes account for most historical
red pipelines here:

| Class | Symptom | Root cause pattern |
|---|---|---|
| **First-contact release job** | A publish job fails on its first real run after `ship` | Job only executes in release pipelines, so it was never exercised: secrets not propagated (especially into nested VMs like Cirrus), cold caches hitting timeouts, wrong artifact lookup paths |
| **CWD/path assumption** | A step "succeeds" but its effect didn't happen; later step fails mysteriously | GitLab preserves `cd` across script lines; relative path resolved elsewhere; `-f`/`|| true` masked it |
| **Silent green** | "Job succeeded" but nothing was published/uploaded | An error branch special-cased to `exit 0` |
| **Missing release-gate wiring** | A test failed but the release published anyway | New test job absent from `release:gate.needs` (deliberate exception: `test:audit` — see rule 3) |
| **Artifact-path drift** | `No files to upload` / downstream job can't find inputs | Workspace layout changed; `artifacts:paths`/lookup globs didn't |
| **Cache death spiral** | Retries keep timing out at the same wall | Caches upload only `on_success`, so every retry starts cold |
| **Flake** | Same job passes on retry with no change | Fixed timeout or exact-string assertion in a cross-platform test |
| **Environment skew** | Works locally, fails in CI image | Tool version differs (strip/binutils, glibc, NDK, Xcode) — check the job's `image:`/runner tag |

## Step 3 — Fix by the hard rules

Apply the rule for the class; do not just patch the symptom:

1. **Absolute paths only** in CI scripts — anchor on `$CI_PROJECT_DIR`. Never rely on a `cd`
   from an earlier line. After any destructive/cleanup line, verify the effect (`ls`, `test -f`)
   rather than trusting `-f`.
2. **No silent green.** Every error path exits non-zero. If a failure is genuinely acceptable,
   model it as `allow_failure: true` on the JOB (visible in the UI), never as `exit 0` in the
   script. Assert outcomes: artifact exists, upload count > 0, store accepted the bundle.
3. **Every new test job goes into `release:gate.needs`** in the same commit. Publish jobs start as
   soon as their own `needs` succeed, so a red test job that is missing from that list does not
   hold anything back — that is how v1.4.0 twice came within one job of publishing past a failed
   test (the `release:gate.needs` comment in `ci/publish.yml` names both). Deliberate
   exception: `test:audit` is `allow_failure: true` and left out on purpose
   (docs/architecture-gates.md) — adding it would let a new advisory block a release.
4. **Secrets into nested environments are passed explicitly** (Cirrus VM, docker-in-docker).
   Never assume a CI variable propagates one level down.
5. **Caches upload `when: always`** so a timed-out job doesn't doom every retry to a cold start.
6. **Flakes get root-caused** — wait on conditions/events, not durations; don't assert exact
   user-facing strings. One commented timeout bump is the ceiling; a second bump on the same job
   means find the real cause.
7. Keep blocking vs `allow_failure`/manual intent explicit in `rules:` — don't accidentally
   promote a manual job to blocking or vice versa.
8. **A merge request pipeline runs three short jobs and nothing else:** `test` always, and
   `test:rust:workspace` and `test:localization-audit` when their `changes:` paths are in the MR.
   One MR finishes in 3-4 minutes (the numbers are in `ci/test-checks.yml`); the author still runs
   `just check` locally, because builds, Playwright, Mac and Android jobs never run for an MR. Don't
   add an MR rule to another job without measuring that the pipeline stays under five minutes:
   a suite that must run before a release gets a default-branch `changes:` rule. A job with no
   `rules:`, or a rule with no `if:`, can start in an MR pipeline;
   `scripts/ci-main-push-pipeline.test.mjs` fails if any job but those three can.
9. **Releases ship from main** (`docs/release/shipping.md`). A job that must run in a release
   lists `- !reference [.release-rules, rules]` (next to its `if: $CI_COMMIT_TAG` rule, which
   now means prerelease tags only), and a job that stamps or publishes the version `needs`
   `check:release-notes` for `RELEASE_TAG`. Read the version from `$RELEASE_TAG`, never
   `$CI_COMMIT_TAG`: a release pipeline has no tag.

## Step 4 — Verify before release day

- **Main-pipeline jobs**: run the job's script locally where possible, merge, then watch the main
  push with `just ci-wait main` and confirm the job ran (not skipped by `changes:`) and passed.
- **Release-only build and test jobs** run in every release pipeline, which stops at `ship` and
  publishes nothing until it is pressed. A pipeline that ends `READY TO SHIP` has exercised them.
- **Publish jobs** (after `ship`) first run for real on release day. Before that:
  1. Run the job's script locally against fixtures or in a dry-run mode (most publish
     scripts are `scripts/*.py|mjs|sh` and run outside CI). Never with real store or
     registry credentials: that publishes.
  2. A numeric prerelease tag (`v1.9.0-4`) runs every build plus `release:gate`, the
     internal release and an internal TestFlight upload (`publish:ios:prerelease`), but no
     other store publish. Tagging is still an ask-first action.
     `release:internal` creates a GitLab Release, so first confirm it still passes
     `--released-at 2000-01-01` (otherwise it takes over `releases/permalink/latest`, the
     production updater URL), and afterwards check that permalink still resolves to the
     stable version.
  3. For the updater path specifically: `node scripts/release-build.mjs e2e` rehearses
     build→sign→serve→verify end-to-end with localdev keys.
- **After a failed release pipeline** (before `ship`): nothing was published. Fix on main,
  then `just release-build` for a release pipeline on the fix. Shipping it is the user's call:
  ask them to approve that exact pipeline (ID, version, commit) before `just ship <id>`.
- **After a failed publish job** (post-`ship`): retry the job. If a store already took the
  upload, account for it before anything else; ask the user before shipping a new version.

Watch a pipeline after pushing a fix with `just ci-wait <pipeline-id|sha|ref>` (Bash
`run_in_background`). It exits 1 on the first blocking job failure without waiting for the slow
tail, and 0 only on success.

## Pre-ship checklist (run when asked for a "pre-ship check" or before /release ships)

- [ ] `just check` green locally
- [ ] Last main pipeline fully green (not "green with failed-but-allowed jobs you care about")
- [ ] `.gitlab-ci.yml` diff since the last tag reviewed against the rules above (`git diff
      $(git describe --tags --abbrev=0) -- .gitlab-ci.yml ci/`)
- [ ] Any NEW publish job since the last release has been exercised (Step 4)
- [ ] `release:gate.needs` still lists every test job except the `allow_failure` reporter
      `test:audit`, non-blocking by design (`grep -A30 'release:gate' ci/publish.yml`)
- [ ] `test:audit` was yellow because it FOUND something, not because it never ran — its log has
      no `AUDIT-DID-NOT-RUN` line (`allow_failure` renders both the same)
- [ ] Updater artifacts: signing is the LAST touch on bytes (mesa patch / notarize / Authenticode
      all happen before `.sig`) — see `docs/release/updater.md`

## Report format

State: pipeline + failing job(s) with links · the class from the taxonomy · root cause (quote the
log line) · the fix and which hard rule it enforces · how it was verified (pipeline link or local
run output) · any follow-up risk (e.g. "publish:ios remains unexercised until the next ship").
