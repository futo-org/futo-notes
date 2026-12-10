---
name: ci-doctor
description: Diagnose and fix GitLab CI/pipeline failures, and harden .gitlab-ci.yml against this repo's recurring failure classes. Use when the user says "pipeline failed", "CI is red", "the release pipeline failed", "publish:android/publish:ios failed", "check the pipeline", "why didn't the release go out", "harden CI", or before shipping ("pre-ship check"). Also load this BEFORE editing .gitlab-ci.yml for any reason — it encodes the hard rules that past pipeline breakage taught.
allowed-tools: Bash, Read, Edit, Grep, Glob
---

# CI Doctor

`.gitlab-ci.yml` is the most-churned file here. Triage by failure class instead of push-and-watch.

Jobs live in `ci/<group>.yml`. A YAML anchor does not resolve across included files: use
`extends:` or `!reference`. Releases ship from main: `docs/release/shipping.md`.

Project `futo-notes/futo-notes` on `gitlab.futo.org`. The curl calls use `$GITLAB_TOKEN`, which
always works; `glab` auth is per-machine.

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

To wait on a pipeline use `just ci-wait <pipeline-id|sha|ref>` in the background. `glab ci list -b <branch>` can parse the branch as a date; use `glab api "projects/futo-notes%2Ffuto-notes/pipelines?ref=$BRANCH"`.

Read the log tail FIRST, then the failing job's `script:` in its `ci/*.yml` file, then the diff of
the commit that broke it (`git log --oneline -5 -- .gitlab-ci.yml ci/`).

## Step 2 — Classify against the known failure taxonomy

Match the symptom before inventing a novel diagnosis. Fixes follow docs/rules.md M11-M16.

- **First-contact release job**: a publish job fails on its first real run; secrets not propagated into a nested VM, cold cache timeout, wrong artifact lookup path.
- **CWD/path assumption**: step "succeeds" but its effect did not happen; `cd` persists across script lines, `-f`/`|| true` masked it.
- **Silent green**: job succeeds, nothing published; an error branch special-cased to `exit 0`.
- **Missing release-gate wiring**: test failed, release published anyway; job absent from `release:gate.needs`.
- **Artifact-path drift**: `No files to upload`; workspace layout changed, `artifacts:paths` did not.
- **Cache death spiral**: retries time out at the same wall; caches upload only `on_success`, so each retry is cold.
- **Flake**: passes on retry; fixed timeout or exact-string assertion in a cross-platform test.
- **Environment skew**: works locally, fails in the CI image; check the job's `image:` and runner tag (strip/binutils, glibc, NDK, Xcode).

## Step 3 — Fix the class, not the symptom

- Secrets into nested environments (Cirrus VM, docker-in-docker) are passed explicitly; never
  assume a CI variable propagates a level down.
- Keep blocking vs `allow_failure`/manual explicit in `rules:`; do not promote a manual job to
  blocking or the reverse.
- `test:audit` is `allow_failure` and outside `release:gate.needs` on purpose.
  Yellow is fine only if its log has no `AUDIT-DID-NOT-RUN` line.
- A merge request pipeline runs `test` always, plus `test:rust:workspace` and
  `test:localization-audit` when their `changes:` paths are in the MR; builds, Playwright, Mac and
  Android jobs never do, so the author still runs `just check`. It uses the MR branch's CI config
  and is not on the branch ref: find it with `glab api "projects/:id/merge_requests/<iid>/pipelines"`
  and wait on its ID or head sha. A job with no `rules:`, or a rule with no `if:`, can start in an
  MR pipeline (`scripts/ci-main-push-pipeline.test.mjs` fails if any but those three can). Add an
  MR rule to another job only after measuring the pipeline stays under five minutes; a suite that
  must run before a release gets a default-branch `changes:` rule.
- A job that must run in a release lists `- !reference [.release-rules, rules]`; a job that stamps
  or publishes the version `needs` `check:release-notes` and reads `$RELEASE_TAG`, never
  `$CI_COMMIT_TAG` (a release pipeline has no tag; it now means prerelease tags only).

## Step 4 — Verify before release day

- After merging CI work, `just ci-wait main` and confirm the job actually ran (not skipped by
  `changes:`).
- A pipeline that ends `READY TO SHIP` has exercised every build and test job. Publish jobs first
  run for real after `ship`: run their `scripts/*` locally against fixtures, never with real store
  or registry credentials (that publishes).
- A numeric prerelease tag (`v1.9.0-4`) runs every build plus `release:gate`, the internal
  release and an internal TestFlight upload (`publish:ios:prerelease`), no other store publish
  (tagging is ask-first). `release:internal` creates a GitLab Release:
  confirm it still passes `--released-at 2000-01-01`, or it takes over `releases/permalink/latest`,
  the production updater URL; afterwards check that permalink still resolves to the stable version.
- Updater path: `node scripts/release-build.mjs e2e` rehearses build, sign, serve, verify with
  localdev keys. Signing is the last touch on bytes (`docs/release/updater.md`).
- Failed release pipeline, failed publish job, and shipping: `docs/release/shipping.md`.

## Report format

Failing job(s) with links, taxonomy class, root cause (quote the log line), the fix, how it was
verified, follow-up risk (e.g. "publish:ios remains unexercised until the next ship").
