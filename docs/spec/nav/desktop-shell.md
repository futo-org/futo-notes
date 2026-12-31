## Desktop shell _(desktop)_

- The sidebar is persistent and resizable (drag the divider, clamped
  240–600px so the full **FUTO Notes** brand remains on one line). A
  single collapse/expand toggle lives in the full-width desktop top band (its
  leading `topband-chrome`, which mirrors the sidebar column) and flips icon +
  label by state; it is the only sidebar toggle on desktop. Width and collapsed
  state persist across sessions. → DrawerSidebar.svelte, NotesShell.svelte,
  DesktopTopBand.svelte, TabsStrip.svelte
- On macOS the native traffic lights are overlaid on our chrome
  (`titleBarStyle: Overlay`); the top band's `topband-chrome` reserves a fixed
  leading gutter (`--macos-traffic-lights-width`) for them in one place,
  independent of sidebar state — so collapsing the sidebar never exposes or
  crowds the buttons. → configureWindowChrome.ts, desktop-shell.css
- On macOS the traffic lights sit on the sidebar toggle's center line, with even
  spacing above them and to their left. → tauri.conf.json,
  configureWindowChrome.ts
- With the sidebar collapsed the toggle carries 20px of visible air on each
  side — to the last traffic light and to the first tab. → desktop-shell.css,
  tabsStrip.css
- On Linux the undecorated window uses one header row: minimize, maximize and
  close live in the desktop top band rather than in a second title row. GNOME's
  `org.gnome.desktop.wm.preferences button-layout` decides left/right placement
  and button order, including layouts split across both sides; other desktops use the trailing
  minimize/maximize/close default. → DesktopTopBand.svelte,
  WindowControls.svelte, window_controls.rs
- Left-side Linux controls reserve their own leading gutter through
  `--linux-window-controls-width`, parallel to the macOS traffic-light gutter,
  so the sidebar toggle and tabs never overlap them. → configureWindowChrome.ts,
  desktop-shell.css
- Every empty area of the top band drags the window — the gaps around the tabs
  and the whole chrome column, traffic-light gutter included; only the buttons
  take clicks. → DesktopTopBand.svelte, TabsStrip.svelte,
  WindowControls.svelte
- The native window title is the active note title followed by "— FUTO Notes";
  Home falls back to the app name. The app name follows the selected language,
  and changing the language keeps the active note in the title. Debug builds
  retain the `FUTO Notes (Dev)` identity in both forms, so tab changes cannot
  erase the dev/prod distinction. This is the title shown by the compositor in
  Alt+Tab and overview surfaces. → TabsStrip.svelte, App.svelte,
  windowTitle.ts
- A `just tauri-dev` instance names itself after its git branch, verbatim, so
  parallel dev instances are distinguishable: the window title's dev identity
  becomes `FUTO Notes (Dev) · <branch>`, the branch shows under the sidebar's
  DEV badge, and the macOS Dock and Cmd-Tab entry reads
  `FUTO Notes (Dev) · <branch>`. A detached HEAD keeps the plain dev identity.
  → tauri-dev.mjs, App.svelte, SidebarHeader.svelte, dev_app_name.rs
- A debug build launched by `just tauri-dev --log` writes its Rust log lines
  and its webview console (`[webview]` lines) to the checkout's
  `.tauri-data/tauri-dev.log` as well as stderr: one file per checkout, never in
  a vault, a new file at each launch; `just desktop-logs` reads it. Cargo's build
  output stays in the terminal. A launch without `--log` forwards no console and
  removes the last run's file; a release build writes no such file and forwards
  no console. → dev_log_file.rs, installDevConsoleForwarding.ts,
  dev_console_log.rs
- Debian and RPM packages install a hidden `futo-notes-tauri.desktop` identity
  alias matching the native Wayland app ID, so compositors resolve the FUTO
  Notes icon in Alt+Tab. The packaged Linux alias (also exported by Flatpak)
  declares the `futonotes://` scheme and receives URLs through `%u`; installed
  packages use that entry instead of creating a runtime handler. On upgrade,
  an old plugin-created handler is migrated only when it is still the default,
  then removed; user-selected handlers are preserved. AppImage and dev runs
  retain runtime registration. The visible `FUTO Notes.desktop` launcher
  remains in place for existing taskbar pins. → linux/futo-notes-tauri.desktop,
  tauri.conf.json, license.rs, platform_integration/linux_deep_link_registration.rs,
  linux-packaging.test.mjs
- The AppImage's launch hook moves `XDG_ACTIVATION_TOKEN` into `DESKTOP_STARTUP_ID`
  when that is unset, and unsets the token, so a window under XWayland
  (`GDK_BACKEND=x11`; the default through 2.0.5 with no NVIDIA GPU) ends the
  desktop's launch and the dock shows it with its icon at once; an in-app restart
  inherits no spent id, except the one that updates from 2.0.5 or earlier. GNOME
  sets both to the same value, AppImageLauncher drops `DESKTOP_STARTUP_ID` before
  it runs an AppImage, and GTK reads only that one.
  2.0.5 integrated by AppImageLauncher 3.0 on Ubuntu 26.04: launched from a pinned
  dock icon, the icon turned into a generic gear for about 7 seconds; launched from
  search, the window had no dock entry for 8 to over 20 seconds.
  → scripts/patch-appimage.mjs, scripts/patch-appimage.test.mjs
- Linux packages advertise the app in the freedesktop Office category and add
  `notes` / `markdown` search keywords. Tauri's `Productivity` bundle category is
  the source value that emits `Office` in the desktop entry.
  → tauri.conf.json, linux/futo-notes.desktop.hbs
- The app registers no file-type associations on any platform: it opens only
  notes inside its vault, so the OS never offers it under **Open With** for
  `.md` files. → tauri.conf.json
- The window is not shown until the shell has painted in its theme: it is
  created hidden and revealed on first render once the stored theme preference
  has been applied, so launching never flashes the webview's white, and an
  `auto` launch on a dark Linux desktop never paints light before the portal
  answers. Rust reveals it regardless after a timeout, so a frontend that never
  paints or a read that never answers delays the window rather than losing it.
  → window_reveal.rs, App.svelte, createAppBootstrap.svelte.ts
- A release build brings the window to the front as it reveals it, so a launch
  the OS did not activate — a relaunch after an update — opens in front of the
  other apps, not behind them; _(macOS)_ an app the user is typing in stays in
  front. Once shown, the window never takes the front back from a later reveal.
  Debug builds skip that focus request, so a dev app an agent launches comes to
  the front only as far as its launch does.
  → window_reveal.rs, docs/qa/desktop-relaunch-focus.md

  > **Gap:** _(Linux)_ revealed by the frontend (the normal path), the window is
  > shown but not focused: tao only queues `show` on GTK's main loop, so the
  > `set_focus` right after it finds the window still hidden and drops it. On
  > Wayland a focus request would also need an activation token, which a
  > relaunched process does not have.

- _(macOS)_ A relaunch of the installed app (after an update installs, after the
  notes folder changes) comes back on a single Dock icon, the pinned one if the app
  is pinned: the new process starts only once the old one has exited. A helper then
  asks LaunchServices up to 500 times whether it still lists the old process,
  stopping when it does not, and waits a quarter of a second more before reopening, which
  gives the Dock time to see the old process end; the Dock offers no signal to wait on.
  If that wait cannot start, Tauri's restart tries to start the new process while
  the old one still runs, on a second Dock icon; the old one ends either way. An
  update from a version without this wait is relaunched by that version, so that
  one relaunch still opens on a second icon until the app quits. → app_relaunch.rs

- Window size, position, maximized and fullscreen state persist across launches.
  The saved position gets a best-effort check: it is restored only when a corner
  of the saved window lies on a monitor attached now, otherwise the OS places
  the window. For a maximized window it checks the maximized position but
  restores the earlier unmaximized one, unchecked. So a window can still open
  partly or wholly off-screen.
  The saved size is restored as saved, in screen pixels, with no check against
  the monitor's size or a changed display scale.
  → window_state.rs (tauri-plugin-window-state)
- _(Linux)_ A window on native Wayland keeps its own record
  (`.window-state-wayland.json`), apart from the one X11 and XWayland keep
  (`.window-state.json`), chosen by the display GTK actually opened. The saved
  size is in screen pixels, which mean a different window under each: an
  XWayland window saved at 1800×1200 on KDE at 1.5× reopened on native Wayland
  at 900×600, and stayed that size. The first native-Wayland launch with no
  Wayland record opens once at the configured 1200×800, neither maximized nor
  fullscreen. That covers an upgrade from XWayland (2.0.5 and earlier with no
  NVIDIA GPU) and also a window that already ran on native Wayland (2.0.6, or
  2.0.3 to 2.0.5 with an NVIDIA GPU), whose state those versions kept in the
  X11 record. After that, each backend restores its own record. A
  `GDK_BACKEND=x11` launch or an older version finds the X11 record as it was
  left, including a size or 0,0 position a native-Wayland run of 2.0.6 wrote
  there. A launch on which GTK has opened no display when the plugin is built,
  or one of a type other than Wayland or X11, neither restores nor saves either
  record. Verified 2026-12-09 on KWin 6.8.4 (virtual output, 1.5×)
  with a record 2.0.5 wrote. → window_state.rs

  > **Gap:** _(Linux)_ on native Wayland, the default on a Wayland session, the
  > window's position is neither captured nor restored (the record's `x`, `y`,
  > `prev_x` and `prev_y` stay 0): Wayland gives an app no request that places
  > its own window, so the compositor chooses where it opens.

- The window cannot be resized below 720×600: the default sidebar plus a usable
  editor, with room for the 600px Settings dialog and its margins, and no
  wider than half of a 1440pt screen. A smaller size saved before the minimum
  existed grows to it on the next launch. → tauri.conf.json
  (`minWidth`/`minHeight`), window_minimum.rs
- The window's own appearance follows the resolved app theme, so the OS draws the
  window frame, the application menu and native dialogs in the app's light/dark
  rather than the system's. On macOS the visible tell is the stroke AppKit
  composites along the window's top edge: white@55% over our dark top band when
  the window is light (a bright hairline on a dark desktop) against white@20%
  when it is dark. On Windows it is the titlebar. On Linux the window carries no
  native frame at all (decorations are off and the app draws its own header
  controls), so it reaches only GTK-drawn surfaces such as the WebKitGTK context
  menu; file choosers are portal-owned and follow the desktop. → theme.ts
  `windowAppearanceFor`, windowAppearance.ts
- On **auto** the window is handed back to the OS on macOS and Windows and pinned
  to the resolved theme on Linux. Same outcome, opposite mechanism, because the
  platforms disagree about what "no preference" means: on macOS and Windows
  pinning a theme stops the platform reporting later system light/dark switches,
  while GTK has no such value — tao maps both "none" and "light" onto
  `gtk-application-prefer-dark-theme = false`, which WebKitGTK also reads as the
  page's own `prefers-color-scheme`, so handing the window back would make a dark
  Linux desktop render light. → theme.ts `windowAppearanceFor`,
  desktop_settings.rs (`linux-theme-changed`)
- On **auto** the resolved theme comes from the OS's own answer, never from the
  page's `prefers-color-scheme`, which echoes the app's own last pin: on a dark
  Linux desktop choosing **Light** and then **Auto** renders dark, and on a light
  macOS desktop choosing **Dark** and then **Auto** renders light, both
  immediately rather than only after a relaunch. Linux reads the xdg desktop
  portal's `org.freedesktop.appearance` / `color-scheme`; macOS and Windows hand
  the window back to the OS and read the theme it then wears, because on macOS
  tao reports no ThemeChanged for the app's own unpin. The reported change and
  then the media query are fallbacks only where nothing answers. → theme.ts
  `resolveAutoTheme`, windowAppearance.ts `releaseNativeWindowAppearance`,
  platform_integration/desktop_color_scheme.rs `read_desktop_color_scheme`
- One desktop light/dark change can arrive alongside unrelated portal signals
  on the same `SettingChanged` stream, and only an exact
  `org.freedesktop.appearance` / `color-scheme` namespace+key match re-resolves
  the theme — settings that merely look like a theme change, such as KDE's
  `ColorScheme` scheme _name_ signal (a different key entirely), are ignored.
  Overlapping theme applies are serialized so the newest request wins, never
  whichever resolved last. → desktop_settings.rs (`read_snapshot`, filtered by
  exact namespace/key rather than string matching), theme.ts
  `applyThemePreference`
  <!-- NOTE (rebase judgment call, flagged for review): this paragraph
  originally documented platform_integration.rs's `desktop_theme_from_setting_changed`,
  a gdbus-output string parser main hardened independently. !277 replaces that
  whole mechanism with desktop_settings.rs's typed zbus reads, which the rebase
  resolution kept (see .rebase-log.md); the burst-signal guarantee still holds,
  just via a different, more robust implementation, so the reference was
  updated rather than left dangling. The desktop accent-following feature
  (which desktop_settings.rs's watcher also carried) was itself reverted by
  !277's own last commit (d916ee15) after review, so the snapshot now only
  ever carries theme. -->
- Linux reads the portal's current color scheme before relying on later change
  signals, so switching Light/Dark back to Auto immediately resolves from the
  desktop rather than from WebKitGTK's app-pinned media query. Older portals
  fall back from `ReadOne` to `Read`. → desktop_settings.rs, theme.ts
- Opening an `.md` already inside the active vault opens that safe note id in a
  tab. Opening an outside `.md` or `.markdown` asks whether to copy it into the
  vault; **Cancel** leaves it untouched, while **Copy into notes** uses the atomic Rust store
  workflow, preserves the filename as the title, copies the file's bytes exactly (no
  final line ending is added), collision-suffixes rather than overwriting, and opens
  the final id. Cold-launch arguments and later
  single-instance launches share this policy. → external_file_open.rs,
  externalFileOpen.ts, `LocalNoteStore::import_markdown`

### Application menu _(macOS)_

- macOS gets a real menu bar owned by the app: **App** (About, Settings… ⌘,
  Services, Hide, Quit) · **File** (New Note ⌘N, New Tab ⌘T, Reopen Closed Tab
  ⇧⌘T, Search Notes… ⌘P, Close Tab ⌘W, Close Window ⇧⌘W) · **Edit** (undo, redo,
  cut, copy, paste, select all) · **View** (Toggle Sidebar ⌘\, Full Screen) ·
  **Window**. → app_menu.rs
- ⌘W closes the **tab**; ⇧⌘W closes the window. macOS resolves a menu item's key
  equivalent before the webview sees it, so the menu — not the keydown handler —
  is what makes ⌘W reach the tab strip at all. → app_menu.rs, tabs.md
- A menu command and its keyboard accelerator run the same shell command; the
  menu's command ids are locked against the shell's dispatch table by a test. →
  registerNotesShellShortcuts.ts, app_menu.rs
- Windows and Linux render no menu bar; their accelerators stay with the
  keydown handler. → app_menu.rs

### Desktop chrome behaves like an application, not a document _(desktop)_

- Chrome shows the arrow cursor — rows, tabs, buttons and toolbar icons never
  switch to the pointing hand, and pressing or dragging a row never shows the
  grabbing hand. Text fields keep the I-beam, the sidebar divider keeps the
  resize cursor, outbound links keep the pointer, and the editor keeps every
  document cursor it had. → desktop-native.css
- Right-clicking chrome opens nothing. Right-clicking inside the editor, inside
  a text field, or on a live selection still opens the native menu — Cut/Copy/
  Paste, Look Up, Share and spellcheck suggestions. The app's own note and
  folder context menus are unaffected. → installDesktopContextMenuGuard.ts
- F5, Ctrl/⌘+R (with or without Shift) and the Refresh key do nothing; the page
  never reloads like a browser tab. → installReloadKeyGuard.ts
- _(macOS)_ Opening a context menu never also activates what is under it: a
  control-click, which WebKit reports as a `click` (and a second one as a
  `dblclick`) alongside the `contextmenu`, leaves the note unopened, the
  folder's expansion unchanged, and no inline rename open. Off macOS the
  secondary button produces no `click` at all and Ctrl+click stays the
  open-in-background-tab modifier. → installDesktopContextMenuGuard.ts
- Settings opens with ⌘, and the sidebar toggles with ⌘\ (Ctrl elsewhere). →
  registerNotesShellShortcuts.ts
- _(Linux)_ Insert does nothing: there is no overwrite mode, so no block caret and no
  typing over the next character, in the editor or any text field in the app window. →
  platform_integration/switch_off_overwrite_key.rs
- Quitting flushes a pending note save first, on every platform. Ctrl+Q on
  Linux and Windows and ⌘Q / App ▸ Quit on macOS close the app window through
  the normal close path; the macOS Quit item is a custom item that closes the
  window rather than AppKit's `terminate:`, which tao 0.34 answers without a
  `CloseRequested` and so skipped the flush (RC-85: ⌘Q within 0.5 s of typing
  lost the edit, 19 of 20 runs). A Dock Quit, an AppleScript `quit` and a
  logout reach the process as that same `terminate:`, so an
  `applicationShouldTerminate:` added to tao's delegate answers
  `NSTerminateLater`, closes the window, and replies once the flush has exited
  the app (`RunEvent::ExitRequested`), so a logout or shutdown waits for the
  flush and proceeds instead of being canceled. On Linux, SIGTERM and SIGHUP
  (logout, shutdown, `kill`) close the window the same way. A vault-change
  relaunch drains the save first too (RC-87). Update & restart drains the
  pending title rename and keeps the title read-only until the app exits or the
  install fails; a page reloaded during the install keeps it read-only until the
  app restarts. Rust saves the open note's body before the process ends: through
  `RunEvent::Exit` when it restarts, and in the updater's before-exit hook on
  Windows, whose installer ends the process without one. → app_menu.rs,
  macos_terminate.rs, terminate.rs, registerNotesShellShortcuts.ts, startNativeShell.ts,
  flushBeforeExit.ts, updater_commands.rs, tests/macos-quit-flush.mjs
- The system "Reduce Motion" setting removes the shell's transitions and
  animations. → desktop-native.css
