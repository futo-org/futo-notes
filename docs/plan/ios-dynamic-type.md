# iOS Dynamic Type + Bold Text

Decisions agreed with Justin on 2026-11-30.

## Goal

All text in the native iOS app (`apps/ios`) follows the system text size and the Bold Text setting, not just the editor. At the default size (L), everything looks exactly as it does today.

## Decisions

1. **Range.** Content grows through all sizes up to AX5. These controls stop growing at xxxL and get the Large Content Viewer on long-press:
   - the editor keyboard toolbar (`Editor/Toolbar/*`)
   - the find-in-note bar (`Notes/Editor/FindInNoteBar.swift`)
   - the Duo/pages bottom bar and its search field (`Notes/List/DuoPagesParts.swift`)
   - the system nav bar and toolbar buttons (stock behaviour)
2. **Live.** Size and Bold Text changes apply while the app is open, including in an open note. The caret, selection and scroll position are kept.
3. **Bold Text.** When Bold Text is on, every weight moves up one step: regular→semibold, markdown bold→heavy, and headings and code each up one step. Plain and bold stay visibly different. Use `legibilityWeight` / `UIAccessibility.isBoldTextEnabled` + `boldTextStatusDidChangeNotification`.
4. **Icons and spacing.** SF Symbols, chips, checkboxes, list numbers, indents and paddings next to text scale with it (`@ScaledMetric` / `UIFontMetrics.scaledValue`). Capped controls stay capped.
5. **Mapping (one `Typography.swift`).** Every style maps to an Apple text style, which sets its growth curve. The base size at L stays exactly what it is today:
   - Editor body 17 → `.body`
   - H1 28 → `.title1`
   - H2 24 → `.title2`
   - H3 21 → `.title3`
   - H4–H6 19/17/16 → `.headline`
   - code 15 → `.callout`
   - table cells 16 → `.callout`
   - note title 22 semibold → `.title2`
   - code header 11 → `.caption2`
   - embeds 13 → `.footnote`
   - list numbers → `.body`

   Use `UIFontMetrics(forTextStyle:).scaledFont(for: base)` with today's base sizes. Editor spacing (line spacing 4, paragraph spacing, 44pt minimum table row, 110pt minimum cell width, the text container inset if it makes sense) is scaled from the body metric. Fixed `.system(size:)` chrome sites move to the same file or to semantic styles. Today's sizes are recorded in the "Current state" section of the plan research. See `TextFirstEditorController.swift:177,233`, `TextFirstStyler.swift:8-9` and `TextFirstTables.swift`.
6. **AX-size layout rule.** It applies once the size is in the accessibility range:
   - Rows laid out side by side stack vertically. The note-row timestamp goes under the title, and paired buttons stack.
   - Note-list titles wrap up to 3 lines, and the preview drops to 1 line.
   - Meaningful text (titles, buttons, the license key) is never cut off with "…". It wraps.
   - Dialogs and cards scroll instead of clipping, including `FolderDeleteDialog`, `NewFolderDialog`, `DestructiveConfirmDialog` and the purchase plate.
   - Editor tables keep scrolling sideways, and cells grow with no extra width cap.
7. **Scope.** This covers Dynamic Type and Bold Text only.
   - Anything noticed in Increase Contrast, Reduce Motion, Button Shapes, Reduce Transparency or VoiceOver labels gets filed as a GitLab issue labelled `ios-a11y`, not fixed here.
   - The Android bold-text gap (Android 14 `fontWeightAdjustment` is ignored by the editor) gets filed as an issue. This MR doesn't touch Android.
   - iPad builds get the shared code but aren't spot-checked.
8. **Spot check.** On an iPhone SE (3rd gen) simulator, or the smallest 375pt-wide phone the installed runtime offers, capture every main screen at L, xxxL and AX5, before and after. Also capture a landscape pass at AX3. The editor fixture is a note with headings H1–H3, a long unbroken word and URL, a checklist, numbered and bulleted lists, a table, inline code and a code block, and bold text. Capture the main screens with Bold Text on as well. Fix problems in this MR, or file them if they're large.
9. **QA pool.** Add a named small-phone device option to `scripts/qa/pool.mjs` / `just sim-boot` (for example `QA_SIM_DEVICE_TYPE=small`) so it can be re-checked later. Don't boot it by default.
10. **Spec.** Add a cross-platform "Text size & bold text" section in `docs/spec/`. Move the Android-only lines (`editor/markdown-elements.md:4`, `editor/mobile/code-blocks.md:6`) under it as items to verify on both platforms.
11. **Delivery.** One MR with before/after screenshots embedded in the body, plus a screenshot grid artifact. Codex review. QA on the simulator and the iPhone.
