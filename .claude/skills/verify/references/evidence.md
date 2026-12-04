# Defect evidence — recording, attaching, retracting

For an MR defect, film the MR branch and `main` side by side with the same script and a clean
start, to tell a regression from pre-existing behaviour. Compare before labelling the finding.

**Obtain every frame through a sanctioned driver:** `just puppet`, bridge reads (explicit
`appIdentifier`), `simctl`, `adb`. Never `osascript`/System Events keystrokes
and never `cliclick`: the process-name lookup they need cannot distinguish a QA
build from the user's installed app, and it has already put keystrokes into a real vault. A clip
recorded that way is not evidence, it is a second incident.

## By surface

- **Desktop / web**: Playwright records natively (`test.use({ video: … })`). Write the scratch
  spec in your scratchpad, copy it into `tests/`, run it, delete it; never commit a QA repro.
- **Android**: `adb shell screenrecord`, then `adb pull`. An unfocused emulator throttles Compose
  frames (M21), so the clip can show stale UI.
- **iOS simulator**: `xcrun simctl io <udid> recordVideo repro.mp4`.
- **What the WebView cannot see** (native dialogs, real drag-and-drop, OS chrome): a full-desktop
  recorder, after checking the display is not locked. Recording the screen is fine; driving it
  from the OS is not.
- **No recorder**: an ordered burst of screenshots stitched with `ffmpeg`, labelled a
  reconstruction.

`libx264` is often absent on these boxes: `-c:v libopenh264` works, and GitLab renders `.mp4`
inline.

The clip must stand alone: a fixed banner naming the branch of each pane, the step and the
observed state.

## Attaching

Upload to the project, then embed the returned markdown in the note body:

```bash
curl -s --header "PRIVATE-TOKEN: $GITLAB_TOKEN" --form "file=@repro.mp4" \
  "https://gitlab.futo.org/api/v4/projects/futo-notes%2Ffuto-notes/uploads" | jq -r .markdown
```

Brief `app-qa` legs to film and attach themselves: the leg that found the bug holds the running app.

## Retracting

**Retract a finding loudly**: a new comment with the evidence that overturned it, plus a
retraction banner opening the original note. A wrong NO SHIP left standing costs the author more
than the bug would have. A retracted story is never carried over into a later pass.
