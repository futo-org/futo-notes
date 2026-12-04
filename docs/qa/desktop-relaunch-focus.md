# The desktop window comes to the front after a relaunch

## Why a person, not a test

Which app is in front is decided by the window server (macOS app activation, the
Windows foreground lock), so no unit test or Playwright run can see it. And only a
release build focuses the window as it reveals it (`window_reveal.rs`); a debug build
only shows it.

## Setup

Run every command from the repo root.

- **A release build opens the real notes folder** (`~/Documents/futo-notes`) unless
  `FUTO_NOTES_DATA_DIR` points elsewhere — whatever its identifier. So never open the
  built app from Finder, the Dock or the Start menu, and give every launch below
  `FUTO_NOTES_DATA_DIR` (a throwaway folder) and `FUTO_NOTES_MULTI_INSTANCE=1`.
- On macOS, build it under the dev identifier, which keeps its app settings apart
  from the real app's:
  ```bash
  just tauri-build --bundles app --config "$PWD/apps/tauri/src-tauri/tauri.dev.conf.json"
  ```
- The relaunch must come from an app that is in front and **quits as it relaunches**,
  as the updating app does. A process started from Terminal, or from any app that
  stays open, is activated anyway, so it shows nothing. On macOS this stand-in
  reproduces v1.9.2's restart (Tauri 2.10.3: start the bundle's binary, exit) and
  passes the two variables to the app it starts:

  ```swift
  // scratch/standin.swift
  import AppKit

  class Delegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
      NSApp.activate(ignoringOtherApps: true)
      DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
        let relaunch = Process()
        relaunch.executableURL = URL(fileURLWithPath: CommandLine.arguments[1])
        relaunch.environment = ProcessInfo.processInfo.environment.merging(
          ["FUTO_NOTES_DATA_DIR": CommandLine.arguments[2], "FUTO_NOTES_MULTI_INSTANCE": "1"]) { $1 }
        try! relaunch.run()
        exit(0)
      }
    }
  }

  let delegate = Delegate()
  NSApplication.shared.setActivationPolicy(.regular)
  NSApplication.shared.delegate = delegate
  NSApplication.shared.run()
  ```

  ```bash
  mkdir -p scratch/Standin.app/Contents/MacOS
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Standin</string><key>CFBundleIdentifier</key><string>org.futo.qa.relaunch-standin</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>' > scratch/Standin.app/Contents/Info.plist
  xcrun swiftc -o scratch/Standin.app/Contents/MacOS/Standin scratch/standin.swift
  ```

- **On Windows, run it only inside the Windows VM** (`scripts/win-vm/`). CI builds a
  Windows installer only for a tag or a protected branch, so for a feature branch
  install the toolchain in the guest and build the installer there with
  `--bundles nsis` and the dev config, as the last run did. Never run it on a machine
  with the real app: the installer shares the real app's
  `futo-notes-tauri.exe` name, so it closes a running FUTO Notes without asking, and
  it takes over `.md` files. The stand-in is any window in front that runs the
  installer the way the updater does, `ShellExecuteW(setup, "/P /UPDATE /R")`, and
  exits at once. Depending on elevation,
  the installer starts the app with the stand-in's environment or with the user's
  saved one, so set the two variables for the user, start the stand-in from a new
  terminal (which then has them too), and remove them after:
  ```powershell
  New-Item -ItemType Directory -Force "$env:TEMP\relaunch-focus" | Out-Null
  [Environment]::SetEnvironmentVariable('FUTO_NOTES_DATA_DIR', "$env:TEMP\relaunch-focus", 'User')
  [Environment]::SetEnvironmentVariable('FUTO_NOTES_MULTI_INSTANCE', '1', 'User')
  # after the run:
  [Environment]::SetEnvironmentVariable('FUTO_NOTES_DATA_DIR', $null, 'User')
  [Environment]::SetEnvironmentVariable('FUTO_NOTES_MULTI_INSTANCE', $null, 'User')
  ```

## The story

1. With another app's window open, relaunch the build (on Windows, through the
   stand-in's installer run), then keep off the keyboard and mouse until it appears.
   ```bash
   open -n scratch/Standin.app --args "$PWD/target/release/bundle/macos/FUTO Notes Dev.app/Contents/MacOS/futo-notes-tauri" "$(mktemp -d)"
   ```
2. Within a few seconds the FUTO Notes Dev window appears **in front** and is the
   active app (on macOS, its name in the menu bar). Before the fix it opened behind the
   other app, which stayed active.
3. Quit it.

## Last run

2026-10-30, macOS 27.0.1, MacBook Air. Release bundles of a3beb27e6 (before) and of
the fix, each relaunched by a stand-in that quit as it relaunched. Before: the other app stayed in front, 3 of 3. After: FUTO Notes Dev was
in front, 3 of 3, its window active in the screenshot. Started from a shell of the app
in front instead, both builds came to the front: that launch shows nothing. Rerun on
the fix through this story's own commands: in front whenever nobody was typing; while
someone typed in another app, that app stayed in front (4 of 4), the window shown
behind it within 0.4 s.

2026-10-30, Windows 11 VM. Real NSIS installers of a3beb27e6 (before) and of the fix.
A stand-in window in front of another app's window ran the installer on
one click. Before: behind the other window 5 of 15; in front the other 10, each time
because the installer's progress window had taken the foreground before the stand-in
exited. After: in front 15 of 15, including the 6 runs where the installer did not
take it.

2026-11-02, same Mac, recorded for the MR. The final build (reveals once per launch)
came to the front 1 of 1; a3beb27e6 stayed behind 1 of 1. The repeat runs above were on
an earlier build with the same first reveal.

## Not proven by this run

- The Windows steps are described, not scripted.
- Windows while the user types in another app: only macOS was run that way.
- A reveal later than the 3 s fallback (a slow notes folder): no run delayed it.
- Linux. It is a known gap (see nav/desktop-shell.md): the frontend's focus request is
  dropped.
- A real downloaded update: the stand-in played the old app's restart; the updater's
  download and, on macOS, the bundle swap did not run.
- Relaunches from Tauri 2.12.5 and later, which go through `open -n` on macOS and are
  activated by LaunchServices anyway; only a probe app ran that path.
