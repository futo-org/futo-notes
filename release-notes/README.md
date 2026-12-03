# Store release notes

One file per stable release, named for its version: `release-notes/v1.7.2.md`.

This is what users read on the App Store and Google Play. Adding the file to
main starts the release pipeline for that version, and pressing its `ship` job
submits both stores (`docs/release/shipping.md`). These files are the only place
that copy comes from — there is no console step left to fix it in.

## Format

```markdown
# v1.7.2

Folders now sync to Windows correctly — a note filed in a folder your other
device created no longer fails to arrive.

Also in this release:

- Faster opening of very large notes.
- Fixed the cursor jumping when you clicked into a note.

## Short

Fixes folder sync on Windows, opens large notes faster, and stops the cursor
jumping when you click into a note.
```

- The `# v1.7.2` title is for reading the diff. It is never shown to users.
- Everything above `## Short` is the **App Store** "What's New" (≤ 4000 chars).
- Everything under `## Short` is the **Google Play** release note (≤ 500 chars).
- The App Store text must not name **Android, Google Play or the Play Store**.
  App Review rejects that (Guideline 2.3.10). Put Android-only items under
  `## Short`, which only Play shows. The gate enforces this.
- `## Short` is optional. Without it the same text serves both, and a body over
  500 characters fails the gate rather than being truncated mid-sentence.

## It is required, and it is checked early

`check:release-notes` runs first in every release pipeline and feeds
`release:gate`. An empty or oversized file fails the pipeline in its first
minutes — before any binary is built and long before either store is published
to. So does editing the notes of a version that is already tagged: that version
has shipped.

To fix the copy after a failure, push the corrected file; that push is itself a
release pipeline for the same version. Check a file before merging:

```bash
node scripts/release-notes.mjs --tag v1.7.2 --check
```

Prerelease tags (`v1.7.2-4`) publish only the internal GitLab release and need no file.

## The website post

After the GitLab release exists, `publish:website-post` turns the same file into
a changelog post on notes.futo.tech: it commits
`src/content/blog/futo-notes-X-Y-Z.md` and the matching `public/llms.txt` line
to the `futo-notes/website` main branch, which deploys itself.

- The post body is the App Store text as written (paragraphs and `- ` bullets
  are already markdown); the summary is the `## Short` text. Section titles are
  bare lines in store text, so they are not turned into headings. For a richer
  post, write it by hand on the website before pressing `ship`.
- If the website already has a post for the version, the job does nothing.
- Without the `WEBSITE_REPO_TOKEN` CI variable the job fails with a clear error
  rather than passing green having published nothing. It is `allow_failure` and
  nothing depends on it, so the failure shows as a warning and never blocks a release.
- `WEBSITE_RELEASE_MODE=mr` opens a website MR for a human to merge instead.

## Writing them

Lead with the fix or feature a user would notice, in their words, not the
subsystem's. "Folders now sync to Windows correctly" beats "fixed vault_fs
parent-absence handling on the non-unix branch". The `/release` skill's
changelog is a good starting point, but it is written for a reviewer reading a
diff — cut anything that only means something to someone who has seen the code.
