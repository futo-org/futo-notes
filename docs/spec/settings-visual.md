# Settings Screen — Visual Spec

How the Settings screen **looks and is laid out**. This is the visual
companion to `settings.md` (which covers behavior).

All colors are CSS custom properties (`src/styles/app.css`). Concrete values
are listed in [Color tokens](#color-tokens) at the end.

The two sections below draw the line between **what is allowed to look
different per platform** (the chrome) and **what must be the same everywhere**
(the content and functionality). The pixel-level walkthrough of the desktop
rendering that used to follow them was one valid presentation, not a
requirement — it duplicated what the component and its CSS already encode and
repeatedly drifted, so it was removed (2026-07-15). The desktop presentation's
authority is the code: `src/features/settings/SettingsScreen.svelte`, its
sibling section components, the `settings*.css` capability files beside them,
and the tokens in `src/styles/app.css`.

---

## Platform-specific (presentation / chrome)

Each shell renders settings with its own native idioms. These differences are
**expected and allowed** — they should not be "fixed" to match desktop.

| Concern             | Desktop / Tauri (`SettingsScreen.svelte`)                                                                                                                                                                                                                        | Native Android (`apps/android/.../ui/SettingsScreen.kt`)                                                                                                           | Native iOS (`apps/ios/Sources/Settings/SettingsView.swift`)                                                                                   |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Presentation        | Modal **centered dialog** — dim overlay, ≤600px wide, ≤960px tall, 48px clear of the window top and bottom, rounded corners, internal scroll                                                                                                                     | **Full screen** — Compose `Scaffold` with a `TopAppBar` ("Settings" + back arrow)                                                                                  | **Sheet** — a `NavigationStack` wrapping a grouped `Form` (title "Settings", inline display mode)                                             |
| Dismissal           | Click overlay / `Escape` / `×` close button in the sticky header                                                                                                                                                                                                 | Back arrow (and system back)                                                                                                                                       | **"Done"** trailing toolbar button + interactive drag-to-dismiss (both suppressed while resetting)                                            |
| Rendering           | HTML/CSS in the WebView; styles from `app.css` tokens                                                                                                                                                                                                            | Compose + Material 3 (`SegmentedButton`, `Surface`, `HorizontalDivider`) themed via `FutoTheme`                                                                    | Native SwiftUI (`Form` `Section`s, `Picker`, `Toggle`, `Link`) tinted `Theme.primary`                                                         |
| Theme control order | **Auto · Dark · Light**                                                                                                                                                                                                                                          | **Light · Dark · Auto**                                                                                                                                            | **Light · Dark · Auto** (segmented `Picker`)                                                                                                  |
| Account header      | None                                                                                                                                                                                                                                                             | None — folded into the single "Sync" row (see settings.md)                                                                                                         | None — folded into the single "Sync" row                                                                                                      |
| Sync UI             | **Inline** in the Sync card (URL, password, Connect / Sync now, links)                                                                                                                                                                                           | A single **"Sync" row that routes to a separate Sync screen** (`onOpenSync`); no inline form                                                                       | A single **"Sync" row** (with SYNCED/LOCAL badge) that presents `SyncView` as a sheet; no inline form                                         |
| Storage / notes dir | **Storage** section — shows path, a danger-colored "This folder is no longer reachable…" line while the vault is missing, "Change directory" (folder picker + app restart), "Reset to default"                                                                   | **Storage** section — "Storage location" row opening the Device/App storage picker; Device storage lets the user choose any folder (see settings/native-shells.md) | **Storage** section — read-only "Notes folder" path readout (selectable, monospaced); no picker (fixed sandbox)                               |
| Editor note         | Absent                                                                                                                                                                                                                                                           | Absent — the "Editor" / "file over app" caption was removed (see settings.md)                                                                                      | Absent                                                                                                                                        |
| About / source link | Absent (version footer only)                                                                                                                                                                                                                                     | **About** section — "Open source" row linking to GitLab + a Version row                                                                                            | **About** section — "Open source" link to GitLab + a "Version" row                                                                            |
| Issue reporting     | Present — "Share crash reports", nested "Send crashes automatically" (shown only while the first is on), and "Report an issue" link, welded into one grouped card. All three rows share the same 16px left inset — nesting is never drawn as a horizontal indent | Present — "Share crash reports" `Switch`, nested "Send crashes automatically" (shown only while the first is on), and "Report an issue" link                       | Present — "Share crash reports" `Toggle`, "Send crashes automatically" `Toggle` (disabled while the first is off), and "Report an issue" link |
| Danger zone         | "Full reset" (modal confirm) + dev-only "Test crash" and "Activate test license"                                                                                                                                                                                 | "Full reset" (modal `ConfirmDialog`) + debug-only "Test crash" and "Activate test license" (in a Debug group)                                                      | "Full reset" (`confirmationDialog`) + `#if DEBUG` "Test crash" and "Activate test license"                                                    |
| Benchmark           | Absent — the Benchmark section was removed from the desktop component                                                                                                                                                                                            | Absent                                                                                                                                                             | Absent                                                                                                                                        |
| Blocking progress   | In-panel overlay (spinner + phase) for Connect and Full reset; a failure is a standard dialog                                                                                                                                                                                            | Full-screen overlay ("Deleting all notes…") during Full reset; Connect handled on the Sync screen                                                                  | Full-screen overlay ("Deleting all notes…") during Full reset; Connect handled in `SyncView`                                                  |

---

## Shared (content & functionality)

Regardless of how a platform draws its settings, the **set of controls, their
copy, their behavior, and their underlying state are the same**. A user moving
between desktop, Android, and iOS should find the same shared capabilities with the
same meanings. This is the part that belongs to the app, not the shell.

**Settings every shell should expose, and what each does:**

- **Theme preference** — three choices: **Auto**, **Dark**, **Light**.
  - "Auto" follows the OS theme. The choice persists across restarts.
  - Backed by the shared appearance preference (`appearance.theme` on desktop).
  - _(The label set and meanings are shared; visual order and control style are
    platform-specific.)_
- **Sync** — connect to a hosted E2EE server and sync.
  - Disconnected: enter **Server URL** + **password**, then **Connect** (which
    connects and runs an initial sync).
  - Connected: **Sync now**, **Forget password** (when a password is saved),
    **Reset connection** (disconnect). Show **last-sync time** and current
    status/errors.
  - Connecting/syncing surfaces progress phases: Connecting → Syncing →
    Reconciling / Uploading / Downloading (`current/total`) _(the granular
    phase/count readout is the desktop inline card; the native shells show
    simpler "Connecting…"/"Syncing…" states, and a fast local sync may only
    ever show a generic spinner)_.
  - See `sync.md` for the authoritative sync behavior.
- **Issue reporting** — opt-in **"Share crash reports"**; when on, a nested
  **"Send crashes automatically"** option. "Nested" here means _dependent_, not
  _indented_: every shell expresses the dependency by presence or enablement
  (desktop and Android show the row only while the parent is on; iOS disables
  it), and on all three the row keeps the same leading inset as its siblings.
  A **"Report an issue"** link opens
  the FUTO Notes GitHub issue tracker
  (`https://github.com/futo-org/futo-notes/issues`). Crash preferences persist
  as `crashReporting.enabled` and `crashReporting.alwaysSend`.
- **Full reset (danger)** — permanently delete all notes and app data. Must be
  **guarded by an explicit modal confirmation dialog**: tapping "Full reset"
  opens a confirm dialog ("Permanently delete all notes and app data? This
  cannot be undone."); only confirming deletes, then reloads. (A bare in-place
  two-tap is not enough — a stray double-tap wiped everything too easily.)
- **App version** — display the running version (`FUTO Notes v<version>`).

**Shared semantics that hold on every platform:**

- The **color/token roles** in [Color tokens](#color-tokens) are the shared
  design vocabulary (primary, text, surface, muted, bg, border, danger, the
  orange `--color-primary` accent). Each shell maps these to its own theming
  system, but the roles and the light/dark intent are shared.
- **One filled button per card.** A Settings card has at most one solid,
  filled action — the thing that card exists to do. Everything beside it is a
  bordered or text-weight control, in whatever idiom the shell uses: two filled
  slabs of equal weight read as two equally likely choices, and they are not.
  _(desktop)_ The Storage card was the counterexample until 2026-09-18 —
  **Change directory** was a full-width filled black slab, which made the one
  piece of housekeeping in Settings its loudest element; it is now a bordered
  secondary control (`settings-btn-secondary`) beside the **Reset to default**
  link. The License plate states the same law for Buy/Renew (license.md
  § States and copy). → `src/features/settings/settingsFields.css`
- **Destructive actions confirm before acting**; long/destructive operations
  block interaction and report progress or error rather than failing silently.
- **Copy is shared** where the same control exists — e.g. "Auto follows your
  system theme.", "Permanently remove all notes and app data". Platforms should
  reuse this wording rather than inventing their own.

**Platform-only items (NOT part of the shared model):** the native **App icon** section and picker (described below); the desktop **Storage**
directory picker (desktop has a user-chosen notes folder; mobile uses a fixed
sandbox) and the dev-only **Test crash** button. These are desktop conveniences
and need not appear on mobile.

---

## Color tokens

Defined in `src/styles/app.css`. Both themes:

| Token                   | Light          | Dark            |
| ----------------------- | -------------- | --------------- |
| `--color-primary`       | `#F26B1F`      | `#FF7A33`       |
| `--color-primary-hover` | `#D9550F`      | `#FF9559`       |
| `--color-text`          | `#0F0F0F`      | `#FAFAFA`       |
| `--color-border`        | `#E5E5E5`      | `#262626`       |
| `--color-surface`       | `#F2F2F2`      | `#171717`       |
| `--color-muted`         | `#737373`      | `#A3A3A3`       |
| `--color-bg`            | `#FCFCFC`      | `#0A0A0A`       |
| `--color-danger`        | `#DC2626`      | `#EF4444`       |
| `--ink-rgb` (overlay)   | `15, 15, 15`   | `250, 250, 250` |
| `--primary-rgb`         | `242, 107, 31` | `255, 122, 51`  |

Theme follows the Appearance segmented control (Auto/Dark/Light); Auto tracks
the system setting.

---

> **Note:** This spec describes the desktop/Tauri presentation. Native iOS and
> Android shells render their own settings UI and may diverge — record such
> divergences as `> **Gap:**` notes in `settings.md`.

## Native app icon picker

- _(native shells)_ App icon appears directly after Appearance using the shell's existing section and row styling, with a thumbnail, selected name, and disclosure affordance.
- _(native shells)_ The picker has an App icon title and a scrollable two-column grid of labeled preview buttons with icon artwork (iOS: a rounded square; Android: the launcher icon itself, in a circle) and a selected checkmark; labels wrap for narrow screens and large text, and selected state is exposed to accessibility.
- _(iOS)_ The picker is a sheet with its own NavigationStack, inline title, and trailing Done button.
- _(Android)_ The picker is an initially expanded Material 3 ModalBottomSheet with the existing TopBar and a Back button.
- _(iOS)_ The **coin badge** is the existing `SupporterCoin` artwork at 26pt, anchored to the bottom-trailing corner of the icon artwork (not of the label) and **overhanging** it: its center sits on the artwork's rounded corner, so about half the coin is outside the icon (like a notification badge) and it never reads as part of the artwork. It has a ring in the surface color so it reads against any icon. It sits on every tile but the current one while the license does not include icons, and never on Standard or Reversed; once the license includes icons it sits on every tile but those two. `02-picker-unlicensed.png`, `04-after-activation.png` in `docs/plan/license-cosmetics/`. (The licensed sketch draws the coin top-trailing; the plan text and this line say bottom-trailing.)
- _(iOS)_ The footnote is centered secondary-color caption text under the grid, with the coin inline at its end.
- _(iOS)_ The ask sheet is a `.sheet` over the picker with a **medium detent** and a drag indicator: the tapped icon's artwork centered at the top with its coin badge overhanging the artwork's bottom-trailing corner the same way, the title as a bold heading, a centered secondary-color paragraph, one full-width filled button, then text links (**I already paid** and **Not now** side by side on link-out; **Not now** alone on key-only). `03-tap-sheet.png`.
- _(iOS)_ The landing header sits above the grid, inside the picker: a rounded tinted panel with the coin on the leading side, `license.explanationLicensed` in bold and `settings.appIcon.license.landing` under it in secondary color. It is not persisted; the plain grid follows on reopen. `04-after-activation.png`, left.
- _(iOS)_ The App icon row's hint is a small coin and `settings.appIcon.license.rowHint` in secondary color, trailing, before the disclosure chevron. `01-settings-row-hint.png`.
- _(Android)_ The same coin badge, footnote, ask, landing header and row hint as iOS, in dp: the flat `ic_supporter_coin` artwork at 26dp with a 2dp surface-color ring, its center on the 80dp circle's bottom-end edge; the footnote's coin inline at its end (announced as the sentence alone); the ask a second, fully expanded ModalBottomSheet with 88dp artwork and a 34dp coin; the landing header a rounded panel tinted with the accent; the row hint an 18dp coin and muted caption before the chevron. → `AppIconSheet.kt`, `SettingsScreen.kt`
