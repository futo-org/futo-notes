# Shipping a release

A release is built and tested on `main`, then published by one manual job, `ship`. Nothing
reaches a store, TestFlight, a GitLab release or the website before `ship` is pressed, and
`ship` only becomes pressable when every test and build in that pipeline passed.

## The flow

1. **Release commit.** Merge (or push) the commit that adds `release-notes/vX.Y.Z.md` for a
   new version. That push starts a **release pipeline**: every test job runs in full,
   whatever the push touched, and every store artifact is built signed at version X.Y.Z.
   `check:release-notes` names the version in the first minute and fails there unless
   exactly one notes file has no tag yet, it is newer than the last release, and its copy
   fits the store limits.
2. **Wait.** `just ci-wait <pipeline>` ends with `READY TO SHIP` (exit 0) once `release:gate`
   passed and the pipeline is held at `ship`. About 35-50 minutes.
3. **Approve.** Shipping cannot be undone. An agent asks the user to approve that exact
   pipeline: its ID, version and commit.
4. **Ship.** `just ship <pipeline>` presses `ship` on that pipeline. It refuses if `release:gate`
   did not pass or a newer main pipeline has a `ship` job, which holds newer code. `release`
   runs first: it uploads the desktop, package and CLI artifacts, creates the GitLab release and
   the `vX.Y.Z` tag on the shipped commit. Then Play production, TestFlight and App Store
   review, F-Droid, the package repos and the website. About 15-20 minutes, plus Apple's
   processing inside `publish:ios:appstore`.

## When something fails

**Before `ship`:** nothing was published and the version is not spent.

- A flaky job: retry it in the same pipeline.
- A real failure: fix it on `main`, then `just release-build`, which starts a release
  pipeline on the new commit (a push that does not touch `release-notes/` is an ordinary
  pipeline). Approve and ship that one.

**After `ship`:** the version is spent once `release` made the tag. Retry the failed
job in the same pipeline. `release` is safe to retry: it re-uploads and keeps a Release it
already made. Before retrying `publish:android` or `publish:ios`, check Play Console or App
Store Connect: if the store already took the upload and only the response was lost, a retry
fails on the used version code or build number. Ask the user before shipping anything else.

## Known limits

These need someone to work around the tooling on purpose, so they are documented rather
than guarded:

- GitLab's own Play button on `ship` skips `just ship`'s newest-pipeline check. Ship with
  `just ship <pipeline>`.
- Pipeline variables set by hand (`RELEASE_TAG`, `CI_COMMIT_TAG`) can steer a pipeline's
  version. `check:release-notes` refuses a non-empty `RELEASE_TAG` on main; the rest relies
  on the project's minimum role for pipeline variables.
- Two release pipelines on the same commit (`just release-build` twice) that are both
  shipped: the second re-uploads that commit's builds, and the stores refuse its duplicate
  version code and build.
- Editing a shipped version's notes while another version waits at `ship` starts a release
  pipeline for the waiting version at the newer commit, which then is the one to ship.
- The package-repo trigger (`pkg-futoinfra:trigger`) turns green when it starts the
  downstream pipeline, not when apt and yum have the package.

## Rules behind it

- **Which pipelines are release pipelines:** `.release-rules` in `ci/templates.yml`: a main
  push that changes `release-notes/v*.md`, or a main pipeline run with `RELEASE_BUILD=1`.
- **The version** comes from `scripts/release-version.mjs` as `RELEASE_TAG` /
  `RELEASE_VERSION`, a dotenv report that every build and publish job `needs`. Build
  scripts read `RELEASE_TAG`; on a prerelease tag pipeline it is the tag. Setting
  `RELEASE_TAG` by hand on a main pipeline fails `check:release-notes`.
- **The tag is the claim on a version.** `ship` and `release` share the `stable-release`
  resource group, `release` refuses a tag it did not make, and every store publish needs
  `release`. Two pipelines of one version cannot both publish.
- **Stable `vX.Y.Z` tags start no pipeline** (`workflow:` in `.gitlab-ci.yml`), so the tag
  `release` creates publishes nothing more. One exception: a stable tag pushed by hand on a
  commit from before this flow runs that commit's old configuration, which published on
  tags. Only `ship` makes stable tags.
- **Prerelease tags** (`v2.0.6-1`) still build from the tag and publish only the internal
  GitLab release (`ci/release-internal.yml`) and an internal TestFlight build
  (`publish:ios:prerelease`, after `release:gate`). The iOS build is the dogfood build, as on
  main: hosted sync on, staging baked, marketing version `2.0.6`, build number the pipeline IID.
  The upload refuses once main has `release-notes/v2.0.6.md`, because a release of 2.0.6
  waiting at `ship` has a lower build number and Apple would then reject it. Tag the next
  version instead.
- **A release pipeline is not auto-canceled** by later pushes to main once
  `check:release-notes` has started (it is `interruptible: false`).
- **iOS dogfood builds** take the next patch after the newest `release-notes/` version
  (`scripts/ios-marketing-version.mjs`), so a dogfood upload never outnumbers the build of a
  release that is waiting at `ship`.
- **Production signing** (the updater key, the Android keystore, Apple distribution)
  happens wherever `RELEASE_TAG` is set: release pipelines and prerelease tag pipelines. A
  release build without the Android keystore fails.
