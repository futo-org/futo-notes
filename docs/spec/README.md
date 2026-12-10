# Behavioral Spec — Source of Truth

What FUTO Notes is supposed to *do*, organized by surface. Plain prose, one
behavior per line. This is the source of truth for behavior across all three
apps (Tauri desktop, native iOS, native Android):

- **Before** changing behavior in an area, read `docs/spec/<area>.md` — "better
  not break X."
- **After** establishing or changing a behavior, add or update the line — "now
  Y is true."

A large area keeps `<area>.md` as a short index and moves each top-level section
into its own file under `docs/spec/<area>/` (a section that is still large splits
again into a folder of its own). Read and edit the section file; the index only
links to it.

A spec line is a requirement, not a test. It exists even when a platform doesn't
satisfy it yet — that's what makes gaps visible.

## Conventions

- A behavior is true on **all platforms by default**. Platform-specific lines
  get a tag: *(Android)*, *(iOS)*, *(desktop)*, *(native shells)*, or
  *(mobile)* — the native text-first editor on iOS and Android alike
  ([editor/mobile.md](editor/mobile.md)).
- `→ path` points at the code or learning doc that is the authority, or where
  the behavior is load-bearing.
- `> **Gap:**` marks a known missing or divergent behavior we haven't closed.
  The notes in these files ARE the inventory — nothing generates an index from
  them. List every open gap with `rg '> \*\*Gap' docs/spec/`. Close one by
  deleting the note in the same commit that makes the behavior true.
  **Exception:** `editor.md` carries no Gap notes and no separate record of them (maintainer
  decision #264, commit 8b4cac8c) — it states what the editor does; do not add one there.

## Areas

| File | Surface |
|---|---|
| [app.md](app.md) | Cross-cutting: render lifecycle, data safety, where logic lives |
| [chat-with-notes.md](chat-with-notes.md) | Chat with notes (experimental, iOS): gate, Settings section, chat screen, proposals, conversations |
| [cli.md](cli.md) | `futo-notes` terminal client: headless Linux, self-hosted password-mode sync |
| [desktop-rust.md](desktop-rust.md) | Desktop Rust adapter architecture, naming, IPC/event stability, and compatibility rules |
| [editor.md](editor.md) | The Markdown editor (engine-backed desktop editor; native iOS/Android editors) |
| [editor-visual.md](editor-visual.md) | Markdown editor appearance and layout |
| [license.md](license.md) | Paid client license: contract, states, deep link, store posture |
| [list.md](list.md) | Note list, home feed, folder browsing, note/folder ops |
| [localization.md](localization.md) | UI language catalogs, selection, lookup, fallback, and formatting |
| [nav.md](nav.md) | Navigation / screen stack |
| [tabs.md](tabs.md) | Desktop multi-tab + keyboard shortcuts |
| [search.md](search.md) | Search |
| [settings.md](settings.md) | Settings (behavior) |
| [settings-visual.md](settings-visual.md) | Settings (visual recreation spec, from desktop/Tauri) |
| [sync.md](sync.md) | E2EE sync |
| [text-size.md](text-size.md) | Text size and Bold Text on the phones |

## Layering (don't confuse these)

- **This** (`docs/spec/`) — behavioral requirements: what the user experiences.
- `desktop-rust.md` also fixes the desktop adapter's intentional organizational
  contract because its module names and ownership boundaries are part of this
  rewrite's acceptance criteria.
- `tests/conformance/*.json` — hand-reviewed pure-rule behavior shared by TS
  and Rust; the rule differential separately checks broad implementation parity.
- `tests/desktop-editor-*-stories.mjs` and `src/features/editor/desktop/*.test.ts` — the
  desktop editor's Puppet stories and unit tests.

These specs reference the lower layers but don't duplicate them.
