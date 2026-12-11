---
name: puppet
description: Drive and read a running FUTO Notes debug build (desktop, iOS, Android) with `just puppet`, the one way to interact with the apps. Use for any task about what the app does: a bug report, "it does X instead of Y", "does this look right", testing on iPhone/Android, reproducing a symptom, verifying a fix, driving the UI or reading real app state. Load it before reading source for a reported behaviour.
---

# Controlling FUTO Notes with `just puppet`

`just puppet` alone prints every command and its arguments; `just puppet actions` lists the
verbs THIS screen offers and what each takes. Read those instead of guessing names.

```bash
just puppet look                             # desktop (default): this worktree's `just tauri-dev`
FUTO_PUPPET_TARGET=ios just puppet look      # iOS: this worktree's simulator
FUTO_PUPPET_TARGET=android just puppet look  # Android: this worktree's emulator
```

Start with `look`, and use it again after `relaunch` and whenever you are lost: the app is often
already running. A phone target claims this worktree's pooled device on its first command (booting
can take minutes). "The app answered nothing" means it is not running: launch it with the command
that answer prints.

For an iPhone preview on Linux, use the `just puppet look` command printed by the active
`just ios-preview` session. Keep its `FUTO_PUPPET_SESSION` setting for every command in
that session. See [remote iOS previews](../../../docs/remote-ios-testing.md#live-simulator-window).

## Use it the way a person does

Every step must be one a person could take **from the screen as it is now**. Verbs that act on
one row refuse a row you cannot see and print the batch that reaches it: run it as printed.

- Find a note as a person would: the search box, or `search` (titles, bodies, tags, folders; 10
  hits, ranked by match, not date). For every note in a folder, or the newest, filter `notes`
  (`notes | grep 'journal/2026/'`). A note id is its vault path without `.md`.
- An id from `notes` or `search` tells you where to go, not that you are there. Open the surface
  before its item: a menu item from an open menu, a setting from Settings.
- On a phone, opening a note replaces the whole screen: `GoBack` to the list before opening another.
- Text from another note travels as a person carries it: `Select`, `Copy`, go there, `Paste`.
- **A note you create and leave empty is discarded** when you leave it, on every platform. Write
  into it first.
- Lines off screen are reached with `ScrollToLine {"line"}` or Find (`OpenFind`, `SetFindQuery`).

Steps that depend on each other go in ONE batch
(`do '[["ToggleFolder",{"path":"work"}],["ScrollToRow",{"noteId":"work/standup"}],["OpenNote",{"noteId":"work/standup"}]]'`),
never commands chained with `;`: a batch stops at a refusal and names the steps it did not run,
while `;` runs the next command on a screen the refused step never changed.

## Receipts

**The receipt is the check.** Every action answers with what it did to the document (in saved
markdown), the app's state (`was → now`), the `vault` (notes added, removed, written) and the
screen (`+` a row appeared, `~` changed, `-` went). Follow it with `doc` or `state` only for what
it does not say.

**Run each action bare and read its receipt whole; never pipe or redirect one.** A `GoBack | grep
status` hid the vault line saying the new note was discarded, and that run reported a note that
no longer existed. A receipt is under 60 lines. Searching a read (`elements | grep standup`) is fine.

Reads never change the app, except `file`, which saves the open note first unless `"save":false`.

Top-level `click`, `tap`, `drag`, `scroll`, `hover`, `type` and `press` are real OS input. Verbs
under `do` are direct: `Insert` runs no keymap or input rule, so Enter does not continue a list.
Aim real input with `{"ref":…}` or `{"text":…}`. Raw coordinates are the numbers `elements`
reports (CSS px desktop, points iOS, dp Android), never a screenshot's. `press Back` is Android's
system Back; `do GoBack` is the app's.

Traps that have cost real runs: `references/gotchas.md`. Editor positions and writing text:
`references/commands/editor-verbs.md`. Where a verb lives: `references/commands/verb-map.md`.

## The rules

1. **See the failure before you edit.** Make the reported symptom happen in the running app and
   quote the `state`, `doc`, receipt or trace that shows it. Reading source until you have a theory
   is not reproduction, and a test you wrote is not either: it asserts what you already believe.
2. **In a trace, the cause is the earliest event that should not have happened.** Fix what emitted
   it. A run that read `focusout`-before-`click` off the trace, then patched the click handler, had
   the cause on screen and fixed the symptom.
3. **Reproduce where the bug lives.** No platform named means desktop (`just tauri-dev`); phone
   wording means that native app on a claimed device. jsdom and headless Chromium are not the WebKit
   desktop ships. A cursor, colour, flash or layout needs the real shell (`at` for the cursor, plus
   `screenshot`); a wrong character, position or selection needs `state` and `doc`.
4. **One driver at a time.** Only `just puppet` touches the app. Retired for driving:
   - `axe` (`tap`, `type`, `swipe`, `describe-ui`) and `scripts/describe-ios-ui.mjs`
   - `adb shell input tap|swipe|text`, `uiautomator dump`, `just android-drive tap`
   - the desktop MCP bridge's `webview_interact` / `webview_keyboard`
   - DOM `.click()` or `execCommand` from a console (they miss Svelte handlers), AppleScript UI
     scripting and click injection (M24)

   Still used as oracles and lifecycle: screenshots, the vault on disk, `just qa-claim|qa-status|qa-release`,
   `just tauri-dev|ios-native|android-native`, `just android-drive state`. To see what a launch does,
   `just puppet relaunch`, not `am force-stop` or `simctl terminate` and a sleep.

5. **A refusal says what to do next.** It prints the batch, the argument meant, or the verbs this
   screen has: open the surface that owns the verb. 409 is a stale position or state; 503 is not
   ready. Never retry the same call unchanged, reach for a retired driver, or sleep. A surface the
   app owns with no verb is a papercut: `papercuts add "<surface>: no verb for <action>" --tag puppet`.
6. **No screenshot to read state.** The editor renders markdown away, so pixels cannot say what is
   selected or saved. A screenshot answers only colour and layout: `just puppet screenshot`, then
   Read the PNG it names.
7. **Name the object, not the pixel.** `OpenNote {noteId}`, `ToggleFolder {path}` once the row is
   on screen; `at`, `show` and real input only when the question is geometric or about input.
8. **The spec is the contract.** If `docs/spec/` states the behaviour, the fix must produce it.
   Editing a spec line to describe your change is moving the goalposts (M2); recording verified
   behaviour it did not cover is a Gap note and welcome.
