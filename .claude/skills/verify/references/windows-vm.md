# Windows — WebView2 in the qemu VM

Use it only for **Windows-only behaviour on real WebView2**: native drag-and-drop (wry's
`dragDropEnabled` swallows HTML5 DnD there), the NSIS installer, clean-machine launch, any
`#[cfg(windows)]` path. Playwright and agent-browser run WebKit/Chromium, so a green E2E proves
nothing about Windows. The harness and its quick-start: `scripts/win-vm/README.md`.

## Stage the build under test

CI builds the signed NSIS `.exe` only in release and prerelease tag pipelines (`windows:sign`).
Download that artifact and rebuild the app ISO:

```bash
export WIN_VM_DIR=~/Developer/win-vm
cp "FUTO Notes_<ver>_x64-setup.exe" "$WIN_VM_DIR/appiso/futo-setup.exe"
genisoimage -quiet -o "$WIN_VM_DIR/app.iso" -J -r -V FUTOAPP "$WIN_VM_DIR/appiso/"
```

The Win11 ISO must be fetched once through a real browser: Microsoft IP-blocks scripted downloads.

## Procedure

Boot, unattended install (the 25H2 setup needs one click past the keyboard screen; do NOT press
keys on later reboots), silent app install from G: (`G:\futo-setup.exe /S`), launch, create a
folder and a root note, drag the note onto the folder, then screenshot **and** verify on disk
(`C:\Users\Quickemu\Documents\futo-notes\<Folder>\<Note>.md`, gone from root). Always screenshot
first and read coordinates off it.

A clean Win11 lacks the MSVC runtime: `MSVCP140_1.dll not found` on launch means the bundled
vc_redist is missing.
