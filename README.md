# FUTO Notes

FUTO Notes is an offline-first markdown notes app with optional E2EE sync. The app is built to be simple, performant, and intelligent. Your notes app shouldn't get in the way of what you actually want to accomplish. FUTO Notes isn't a place to garden, it's a place to think and remember.

Follow [FUTO Notes on Harbor](https://harbor.social/a1a7b96b2d380ac84667201e63c4d2ee8a50eef371be4390500856db42645ae1).

## Sync Server

The sync server lives in a separate repo:

<https://gitlab.futo.org/futo-notes/futo-notes-server>

## Command-line client

`futo-notes`, a terminal client for one vault on a headless Linux or macOS machine, lives in
[apps/cli](./apps/cli/README.md); its behavior is specified in [docs/spec/cli.md](./docs/spec/cli.md).
Every release carries it for Linux (x86_64, arm64) and macOS (arm64, x86_64): the
[install page](./apps/cli/README.md) has the download, checksum and setup steps. Do not point it at
a vault the desktop app has open: the two do not coordinate writes, so running both on one vault
can lose edits.

## Development

New here? See [CONTRIBUTING.md](./CONTRIBUTING.md) for machine setup, then
[AGENTS.md](./AGENTS.md) for architecture and conventions.

## Linux troubleshooting

If the window is blank or crashes during startup, force WebKitGTK's software-rendering path:

```bash
FUTO_NOTES_SOFTWARE_RENDER=1 futo-notes-tauri
```

FUTO Notes enables this workaround automatically when it detects an NVIDIA GPU. An explicit
`WEBKIT_DISABLE_DMABUF_RENDERER` environment value always takes precedence. To test or force the
GPU path despite NVIDIA detection, launch with `FUTO_NOTES_SOFTWARE_RENDER=0`.

On a Wayland session FUTO Notes runs on native Wayland. At a fractional display scale (1.25×,
1.6×) text there can look slightly soft, because WebKitGTK on Wayland draws only at whole-number
scales. Running it under XWayland can draw sharper text on desktops that let X11 apps scale
themselves (KDE's "apply scaling themselves"):

```bash
GDK_BACKEND=x11 futo-notes-tauri
```

Under XWayland the window can stay blank on NVIDIA GPUs, and some desktops (COSMIC) draw their own
title bar above the app's. Versions 2.0.0 through 2.0.5 ran under XWayland by default (from 2.0.3,
not when they detected an NVIDIA GPU); if the window is blank or stops updating on one of those, run
it with `GDK_BACKEND=wayland` instead.

If a note's tab opens but its content never loads and the window stops responding, and the
terminal shows `the web process ended (Crashed)`, check whether the CPU has AVX:

```bash
grep -m1 '^flags' /proc/cpuinfo | grep -qw avx && echo AVX || echo "no AVX"
```

Many older Pentium and Celeron models have none, and WebKitGTK 2.52 crashes on them. FUTO Notes
switches off the WebKit features that reach that crash by itself. If a note still never loads,
quit FUTO Notes completely (if the frozen window won't close, end it from your system monitor),
then start it with WebKit's JavaScript JIT off:

```bash
JSC_useJIT=0 futo-notes-tauri
```

If the AppImage's window goes blank as soon as a note with an emoji opens, and the terminal shows
`colrv1_configure_skpaint`, you are running the 2.0.6 AppImage or an earlier one on a system
whose colour-emoji font is COLRv1 (Fedora's default). Newer AppImages fix this; until you update,
use the rpm or deb package: they use your system's WebKit and FreeType, which match, so they do
not hit this crash.
