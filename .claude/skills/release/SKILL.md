---
name: release
description: Cut a release - changelog with Zulip mentions, store release notes, ship, announcement. Use when the user says "release" or "merge and release".
argument-hint: [version, e.g. v0.0.8]
allowed-tools: Bash, Read, Write, Edit, Grep, Glob
disable-model-invocation: true
---

# Release

The flow, gates and failure handling are `docs/release/shipping.md`: follow it, do not restate it.
A small non-release change is just pushed (docs/rules.md §5); this skill is for a release.

Setup: `glab` authenticated; clipboard via `wl-copy` or `pbcopy`; Zulip bot credentials
`ZULIP_RELEASE_BOT_EMAIL` / `ZULIP_RELEASE_BOT_KEY` in `~/.zshrc`.

## 1. Changelog

Write it from the real diff since the last stable tag (`git fetch origin --tags`,
`git diff <last tag>..HEAD`), not commit messages. Fetch recent `#futo-notes` Zulip messages (the
`zulip` skill) to credit people whose requests or bug reports were addressed. Three versions,
shown to the user for edits before anything else:

- **Zulip**: silent mentions, `@_**Full Name**`.
- **GitLab**: same text, plain names.
- **Store** (App Store and Play users, not people who read the diff): lead with what a user would
  notice. The App Store body never names Android or Google Play (rejected v1.9.0, Guideline 2.3.10);
  Android-only items go only in `## Short`.

## 2. Store notes and the release commit

Version: `$ARGUMENTS`, else suggest a semver bump of `git describe --tags --abbrev=0 --exclude '*-*'`
and ask. Write `release-notes/v<version>.md` (format: `release-notes/README.md`), run
`just release-notes-check v<version>`, commit it with the changes in the MR. Merging or pushing
that file is what starts the release pipeline. Put the GitLab changelog in the MR description
(`glab mr update`) and the Zulip one on the clipboard.

## 3. Wait, ask, ship

`just ci-wait <release pipeline id>` in the background (the main pipeline of the merge commit that
has a `ship` job; never the moving `main` ref). Shipping is irreversible: ask the user, as numbered
plain-text options, to approve that pipeline's ID, version and commit, then `just ship <id>`, then
`just ci-wait <id>` again. Announce only after it ends `success`.

Store lore:
- `publish:android` releases to Play production and Play can still reject after it commits
  (v1.8.0, 28 minutes later): check Play Console's Publishing overview before calling Android
  shipped. A 403 `PERMISSION_DENIED` at "Committing" means the service account lacks "Release to
  production".
- `publish:ios:appstore` waits 5-30 minutes for Apple to process the build (60m timeout). A timeout
  is not a failed release; retry once App Store Connect shows it processed. Review then takes a day
  or two and the version goes live on approval.

## 4. Announce

Show the user the Zulip changelog and ask. Then post to `#futo-notes`, topic `Releases`:

```bash
source ~/.zshrc && curl -sSX POST "https://zulip.futo.org/api/v1/messages" \
    -u "$ZULIP_RELEASE_BOT_EMAIL:$ZULIP_RELEASE_BOT_KEY" \
    --data-urlencode 'type=channel' --data-urlencode 'to=futo-notes' \
    --data-urlencode 'topic=Releases' --data-urlencode "content=$ZULIP_CHANGELOG"
```

If it fails, the changelog is still on the clipboard for a manual post.
