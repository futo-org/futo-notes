# FUTO Notes

FUTO Notes is an offline-first markdown notes app with optional E2EE sync. The app is built to be simple, performant, and intelligent. Your notes app shouldn't get in the way of what you actually want to accomplish. FUTO Notes isn't a place to garden, it's a place to think and remember.

## Sync Server

The sync server lives in a separate repo:

<https://gitlab.futo.org/futo-notes/futo-notes-server>

## Command-line client (early preview)

`futo-notes`, a terminal client for one vault on a headless Linux machine, lives in
[apps/cli](./apps/cli/AGENTS.md); its behavior is specified in [docs/spec/cli.md](./docs/spec/cli.md).
It is an early preview for dogfooding, not a release: build it with `just build-cli-static`, or
download the binary from the manual `build:cli:linux` CI job. Do not point it at a vault the
desktop app has open: the two do not coordinate writes, so running both on one vault can lose edits.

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

On a Wayland session FUTO Notes runs under XWayland, where text stays sharp at fractional display
scales, except with an NVIDIA GPU, where XWayland can leave the window blank and the app runs on
native Wayland. If the window is blank or stops updating on a Wayland session, run it on native
Wayland:

```bash
GDK_BACKEND=wayland futo-notes-tauri
```

`GDK_BACKEND=x11` runs it under XWayland.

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
