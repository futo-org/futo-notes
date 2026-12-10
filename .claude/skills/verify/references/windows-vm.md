# Windows — WebView2 in the qemu VM

Use it only for **Windows-only behaviour on real WebView2**: native drag-and-drop (wry's
`dragDropEnabled` swallows HTML5 DnD there), the NSIS installer, clean-machine launch, any
`#[cfg(windows)]` path. Playwright and agent-browser run WebKit/Chromium, so a green E2E proves
nothing about Windows. The harness and its quick-start: `scripts/win-vm/README.md`.

## Stage the build under test

Two builds, both in the README's quick start: a debug build cross-compiled with `cargo xwin` and
copied in over the guest's ssh (`ssh -p 2222 Quickemu@localhost`), or, for the installer and
clean-machine launch, the signed NSIS `.exe` that CI builds only in release and prerelease tag
pipelines (`windows:sign`), staged as `app.iso`. VNC (`localhost:5910`) listens on localhost only.

The Win11 ISO must be fetched once through a real browser: Microsoft IP-blocks scripted downloads.

## Procedure

Boot, unattended install (the 25H2 setup needs one click past the keyboard screen; do NOT press
keys on later reboots), silent app install from G: (`G:\futo-setup.exe /S`), launch, create a
folder and a root note, drag the note onto the folder, then screenshot **and** verify on disk
(`C:\Users\Quickemu\Documents\futo-notes\<Folder>\<Note>.md`, gone from root). Always screenshot
first and read coordinates off it.

A clean Win11 lacks the MSVC runtime: `MSVCP140_1.dll not found` on launch means the bundled
vc_redist is missing.
