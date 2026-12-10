# Desktop screenshots and frame evidence

Resolve and verify the target through [the desktop workflow](desktop.md) before capture.

### Screenshots without stealing focus

Several sessions QA this app in parallel on one Mac while the human types in a terminal on
another space. Anything that activates an app (`open -a`, a window raise) yanks them
mid-sentence: treat activation as a cost you justify, not a default.

A macOS window stays live on another space, so capture it there: `just puppet screenshot` (the
bridge's native capture, ~19 ms), or `just qa-shot` without a live bridge (by window id, so a
naive window enumeration missing it is no reason to activate the app). On Linux,
`just puppet screenshot` is WebKitGTK's own snapshot and does not prove compositor pixels.
`just sim-boot` does not foreground Simulator.app unless `SHOW=1`.

### Frame-dependent measurements need a VISIBLE window

WebKit can suspend `requestAnimationFrame` while a window is occluded or the Wayland session is
locked, and `document.hasFocus()` or `visibilityState` cannot prove frame delivery. Load
`scripts/perf/tab-switch-probe.js` and run `await __tabSwitchProbe.check()` (`framesLive` within
1200 ms) before any paint measurement; bound any new frame wait too.

`await window.__TAURI__.window.getCurrentWindow().show()` through the bridge may reveal a hidden
verified dev window, but showing proves neither focus nor live frames. The webview's
`setFocus()` is denied; on macOS, launching a second copy of the verified worktree debug binary
requests focus through `tauri-plugin-single-instance` (KDE Wayland may refuse it). Never send
OS-level input to raise a window (M24).

On Linux, `just desktop-headless just tauri-dev` runs the owned stack under a private compositor.
An existing app stays on its original compositor, so restart it inside the wrapper. Re-check
`framesLive` there too; if no owned compositor delivers frames, the leg is BLOCKED. The wrapper
gives KWin its own config home and runs a rootful `Xwayland` whose `DISPLAY` it exports, because
`just tauri-dev` runs the app on X11. Do not set `FUTO_DEV_WAYLAND=1` there for paint: on native
Wayland the app gets no frames (puppet keys and clicks still arrive, so it serves an input
question). Never shim `requestAnimationFrame` in-page to push an animation along: the shim
advances state with nothing painted, so its result is not frame evidence.

`__tabSwitchProbe.measure(7, 7, { frameless: true })` reports content timing only: it proves no
animation, scrolling, visual stability or painted latency.

### What the DOM says is not what the screen shows

`getBoundingClientRect` reports geometry against the **main thread's** scroll offset, while WebKit
scrolls this container on its own thread, so a rAF probe can report "rows cover the viewport" for
a frame that painted empty. For scroll and animation defects, use macOS native capture (fast
enough to catch a 5-frame event), decode with `pngjs` and score the region; Linux has no
equivalent, and a DOM screenshot does not substitute. Worked example:
`docs/perf/tab-switch-baseline.md`.
