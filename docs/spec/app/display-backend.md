## Display backend _(Linux desktop)_

- Packaged Linux builds run under XWayland on a Wayland session: when the user
  has not set `GDK_BACKEND` and no NVIDIA GPU is detected, the app sets `GDK_BACKEND=x11,wayland` before GTK
  starts, so X11 is tried first and native Wayland is the fallback for a
  session with no X server. WebKitGTK is GTK3, which on native Wayland renders
  only at whole-number scales: at a 1.6× display it draws at 2× and the
  compositor shrinks the window, softening every glyph; under XWayland (KDE
  "apply scaling themselves") it draws at the true scale. A user-selected
  backend is preserved, so `GDK_BACKEND=wayland` runs native Wayland. The
  AppImage launch hook replaces tauri-bundler's unconditional
  `GDK_BACKEND=x11` export (upstream tauri#8541) with a no-op `:` line and
  leaves the choice to the app, so deb, rpm and AppImage pick the same way.
  `just tauri-dev` sets the backend itself (X11 by default,
  `FUTO_DEV_WAYLAND=1` for Wayland). → `apps/tauri/src-tauri/src/platform_integration.rs`,
  `scripts/patch-appimage.mjs`, `scripts/patch-appimage.test.mjs`, `scripts/tauri-dev.mjs`
- With an NVIDIA GPU (the same detection as the DMA-BUF workaround below) the
  unset default is `GDK_BACKEND=wayland,x11`, native Wayland first, as deb and
  rpm installs ran before 2.0.0: under XWayland on NVIDIA the window stayed blank (GitHub #67,
  Kubuntu 24.04). Reproduced 2026-11-28 on an RTX 4060 (driver 620.70) in a nested
  KWin: v1.9.4 and v2.0.0 alike drew a blank window with WebKitGTK's GPU renderer
  under XWayland 23.2 (Kubuntu 24.04's) and under Fedora 45's, and drew the page on
  native Wayland. → `apps/tauri/src-tauri/src/platform_integration.rs`
- Under XWayland the app draws at the scale XWayland expects of its apps even
  when the desktop publishes a lower one (KDE with "apply scaling themselves"
  can publish 96 DPI on a 1.6× display, which drew the app at 1×). Before GTK
  draws, the app compares the scale X11 would give (GTK's window scale × font
  DPI ÷ 96) with XWayland's: each X11 monitor's pixels over the same display's
  logical size in the compositor (xdg-output), matched by output name (an
  older XWayland's lone `XWAYLAND0` pairs with the lone display), the largest
  kept. When X11 falls 2% or more short, the app starts itself again with
  `GDK_DPI_SCALE` making up the difference, passing on the launcher's
  `DESKTOP_STARTUP_ID`. It never lowers a scale (a user's text scaling stays),
  does nothing where XWayland's scale is 1 (the compositor scales X11 windows
  itself, as KDE "scaled by the system" does, and any DPI is the user's) or on
  an X server without the XWAYLAND extension, gives the compositor 500 ms to
  answer, and is off when `GDK_SCALE`, `GDK_DPI_SCALE` or `WAYLAND_SOCKET` is
  set. Under any X11 display the configured window size
  and minimum are CSS sizes, so they grow by the font-DPI factor: the first
  window at 1.6× is 1200×800 CSS pixels. One scale serves every display, as for
  any X11 app. Verified 2026-11-24 on KDE Plasma 6, HDMI-A-1 3840×2160 at 1.6×
  publishing 96 DPI: `devicePixelRatio` 1.5999959707260132, a fresh window
  1200×800 CSS pixels. → `apps/tauri/src-tauri/src/platform_integration/xwayland_scale.rs`,
  `apps/tauri/src-tauri/src/platform_integration.rs`
- The AppImage strips its bundled `libwayland-client.so.0` so native Wayland
  (the fallback, or a user's choice) uses the host library that matches host Mesa. WebKitGTK DMA-BUF rendering is
  disabled automatically when an NVIDIA DRM device or loaded NVIDIA kernel
  module is detected; Intel and AMD use the GPU renderer. An existing
  `WEBKIT_DISABLE_DMABUF_RENDERER` value is preserved, and
  `FUTO_NOTES_SOFTWARE_RENDER=1` forces the workaround when automatic detection
  misses while `FUTO_NOTES_SOFTWARE_RENDER=0` forces the GPU path despite NVIDIA
  detection. The hook rewrite and user override are guarded
  by `scripts/patch-appimage.test.mjs`. The stripped library was verified
  2026-07-22 on CachyOS/niri via socket-peer inspection, under the earlier
  Wayland-first order: the patched AppImage connected to
  `/run/user/1000/wayland-1` with no EGL abort. → `scripts/patch-appimage.mjs`,
  `apps/tauri/src-tauri/src/platform_integration.rs`
- The AppImage's launcher points `LD_LIBRARY_PATH` into the AppImage. The app drops
  those entries at startup and keeps the user's own, so the programs it runs (the
  bundled `xdg-open` and `xdg-mime` and the host tools they call,
  `update-desktop-database`, `gdbus`, `gsettings`) load the host's libraries. WebKit's
  helper processes get the AppImage's libraries back from a launcher in front of each.
  Through 2.0.5 those programs inherited the AppImage's older libraries and crashed
  on newer distros (`cut` and `touch` on `LIBSYSTEMD_254` under Ubuntu's Rust
  coreutils, `gdbus` and `update-desktop-database` on a missing GLib symbol under
  Arch), which could leave the `futonotes://` scheme unregistered and the desktop
  color scheme unread. The AppImage's directories are `0755`.
  → `apps/tauri/src-tauri/src/platform_integration/appimage_library_path.rs`,
  `scripts/patch-appimage.mjs`, `scripts/patch-appimage.test.mjs`
- On an x86-64 CPU without AVX running WebKitGTK 2.51.4 through 2.52.x, the app sets
  `JSC_useOMGJIT=0` and `JSC_useWasmIPIntLoopOSR=0` before WebKit starts,
  keeping a value the user set. In those releases JavaScriptCore's JIT probe
  saves registers with the AVX instruction `vmovaps` on every x86-64 CPU
  (webkit.org/b/306004, fixed in 2.53.1 and 2.54.0), so the web process died
  with an illegal instruction the first time the editor's WebAssembly reached
  it: a note's tab showed an empty "Untitled" page and the window stopped
  answering, and a launch with a note path never drew it. This matches
  GitHub #67 (Kubuntu 24.04, 2.0.0–2.0.3; 1.9.4, with no WebAssembly, works);
  the reporter's CPU is not confirmed. In a release build (no assertions, no
  debug options) only three WebAssembly paths reach that probe in 2.52: the
  interpreter entering BBQ (the first WebAssembly JIT tier) mid-loop, BBQ
  attempting to enter OMG (the optimizing tier) mid-loop, and OMG catching an
  exception. The two
  options close all three and keep the JavaScript JIT and BBQ. `JSC_useJIT=0`
  is the README's fallback. These options do not cover a CPU whose AVX the OS
  switched off (`noxsave`): WebKitGTK 2.52.6's JavaScriptCore reads only the
  CPU's AVX bit, so other JIT paths can still emit AVX there.
  Reproduced 2026-12-07 with Ubuntu 24.04's
  2.52.6-0ubuntu0.24.04.2 and the web process under `qemu-x86_64 -cpu
  Westmere`: v2.0.3 crashed opening a note, launching into one, and opening a
  2,900-line note (with only `JSC_useOMGJIT=0` it still crashed, from the
  interpreter's loop entry); v1.9.4, WebKitGTK 2.50.4, `-cpu IvyBridge` (AVX),
  `JSC_useJIT=0` and the two options each drew the note. The fixed build
  (compiled on Ubuntu 24.04), with its main process on the same emulated CPU,
  set both options in the web process and drew the note, the 2,900-line note
  and a launch with a note path; on a host CPU with AVX it set neither. →
  `apps/tauri/src-tauri/src/platform_integration/no_avx_cpu.rs`
