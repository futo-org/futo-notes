# AGENTS.md - Shared Svelte App

## Traps

- **Desktop editor ownership:** the desktop host (`lib/platform/tauri/editorHost.ts`) owns which note is open and what was last saved. The note session only asks for rename, save-now and switch; it never writes a body or keeps its own baseline.
- **CSS cascade:** `@layer(components)` loses to _any_ unlayered CSS on origin, not specificity, and every `.css` a component imports directly is unlayered. A layered rule can look applied on an ancestor and still lose. Editor styling lives in `features/editor/desktop/desktop*.css`.
- Dark mode is `[data-theme='dark']` overrides on the `@theme` tokens in `src/styles/theme.css`; there is no `dark:` variant.
- Read callback props like `onchange` lazily inside callbacks, not in an `$effect` body; tracking them destroys and recreates the editor.
- Note/folder/search work goes through `getLocalNoteStore()`; `PlatformFS` is only for shell storage, images and capabilities. `vaultImageSrc.ts` is the single owner of image-reference → URL mapping.
- Full-text search belongs to the Rust store: never build or persist a body index in JavaScript.
- `window.confirm()`/`alert()` do **not** block in Tauri's webview: use `confirmDialog()`; `@tauri-apps/plugin-dialog` is for file/folder pickers only.
- New persisted setting: add it to `AppState` (`src/shared/state/appState.ts`), guard it in `sanitize()`, default it in `defaultState()`. UI-layout state goes in `.app-config.json` via `getConfig`/`saveConfig`.
- New markdown construct: spec line first, then the Rust engine change (`crates/futo-notes-editor`) with tests, then the desktop paint under `features/editor/desktop/`.

## Verification

Beyond `just check`: a UI flow runs its Playwright spec (`pnpm exec playwright test tests/<spec>`); desktop-editor behavior gets a Puppet story in the matching `tests/desktop-editor-*-stories.mjs` plus a manual pass in `just tauri-dev`; CSS changes get a screenshot spot-check.
