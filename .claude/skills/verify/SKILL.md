---
name: verify
description: Run the right verification chain for recent changes (build, tests, smoke checks, UI) and see a change running for real on any platform — the desktop Tauri app, the web dev server, the native iOS simulator, the Android emulator or device, or Windows WebView2 in the qemu VM. Use when the user says "verify", "check this", "does it work", "test it", "make sure X works", "run it on the simulator", "screenshot the app on Android", or after finishing a feature or fix.
---

# Verify

**Change verification** ("verify", "does it work" after edits): `just orient --json` gives the
diff (`changes.all`; `--base <ref>` for another base), and `just check` runs the checks those
paths need and prints its plan. `docs/rules.md` §7 maps each layer to its chain;
`just prepush` for broad or risky work. **Feature verification** ("verify wikilinks work"): pick
the suites covering the feature and check it by hand in the app.

While iterating, run only the tests you name; run the complete chain once, before the commit.
Report any platform leg you could not run.

To act on any running app, use the `puppet` skill. Read `references/session.md` before app QA
(isolation, devices, verdicts, teardown), then only the playbook you need: `references/desktop.md`
(web and Tauri), `ios.md`, `android.md`, `windows-vm.md`; defect capture is `references/evidence.md`.
macOS hosts can run iOS, Android and desktop; Linux runs Android, desktop and the Windows VM.

### shared — note-rule conformance

The reviewed goldens, then the consumers that call the changed rule (the page's
`$lib/rules` tests, the native title/folder tests):

```bash
just test-rust
just test-unit src/lib src/features/notes src/features/folders
```

## UI verification

Anything user-facing gets seen running in the real app; skip only test-only or CI-only changes.

- **Web or Tauri:** the web dev server stubs every Tauri command. A change touching `invoke`,
  `@tauri-apps/*` or `rustCore` needs Tauri; only pure CSS, markdown or decorations may use web.
  Unsure means Tauri.
- **Invisible behaviour still needs verification** (fire-and-forget calls, warmups, prefetches):
  confirm through logs, disk or the server that the call fired.
- **A screenshot of a spinner is not verification.** Wait for the ready condition with a bound;
  if it never comes, report **STUCK** and read the platform's logs.
- **Restart-only behaviour** (crash dialog on relaunch, preference recovery, scan on launch):
  trigger, `just puppet relaunch`, verify. These break most often.
- Before calling an affordance missing, check context menus, long-press and swipe actions

## Report

Record checkout path, platform, comparison base, tested SHA and any dirty changes; list commands,
exit codes, observed behaviour and evidence paths, and the verified desktop target or claimed
device. If code or installed artifacts changed after a check, rerun it rather than carrying its
PASS forward. Distinguish **Blocked** (the environment cannot exercise it: say why) from **FAIL**
(observed wrong behaviour). Never commit private conversation excerpts or real-vault content as
evidence.
