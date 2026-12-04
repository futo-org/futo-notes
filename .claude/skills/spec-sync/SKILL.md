---
name: spec-sync
description: Keep docs/spec/ (the behavioral source of truth for all three apps) in lockstep with reality. Use when the user says "update the spec", "record a gap", "close that gap", "spec pass", "is the spec up to date", after landing any behavior change, or when QA findings need to be turned into spec lines. Owns the full gap lifecycle - hidden-affordance verification, gap wording, and runtime-verified closure.
allowed-tools: Bash, Read, Edit, Write, Grep, Glob
---

# Spec Sync

`docs/spec/<area>.md` states what the app should do across desktop, iOS and Android. Line
conventions (one behavior per line, platform tags, `→ path` authority refs, dated verification)
are `docs/spec/README.md`; reference `tests/conformance/*.json` and the desktop editor suites, never
duplicate their cases as prose. The `> **Gap:**` notes ARE the gap inventory: `rg '> \*\*Gap' docs/spec/`.

## Mode A — After a behavior change (the default, run on every behavior-touching diff)

1. Map the changed files to spec areas:

   | Changed | Spec file |
   |---|---|
   | `src/features/editor/` (desktop editor), `packages/editor` | `editor.md` (+ `editor-visual.md` for visual changes) |
   | Note list, sidebar, drawer, ForYouPage, note actions | `list.md` |
   | Routing, shell chrome, tabs | `nav.md`, `tabs.md` |
   | search* (TS or `futo-notes-search`) | `search.md` |
   | Settings screens | `settings.md` (+ `settings-visual.md` for visual changes) |
   | sync* (TS), `crates/futo-notes-sync`, `sync.rs`, server contract | `sync.md` |
   | App init, appState, updater, crash reporting, vault location | `app.md` |
   | `crates/futo-notes-license`, license UI | `license.md` |
   | `languages/*.json`, `localizedText` call sites | `localization.md` |
   | `apps/tauri` Rust: IPC, watcher, trash, updater glue | `desktop-rust.md` |

2. Read the relevant sections. For each behavior your diff established, changed, or removed:
   update the line, or add one in the matching section. Match the house style above. For sync
   behaviors, name the guarding test/scenario on the line (e.g. "Regression-guarded by the
   `image sync roundtrip` cross-platform scenario").
3. If the change closes or opens a gap → Mode B/C.

## Mode B — Recording a gap

A gap is a known missing or divergent behavior, recorded inline where the requirement lives.
**Exception: never add a `> **Gap:**` note to `docs/spec/editor.md`** (maintainer decision #264, commit
8b4cac8c, 2026-10-06) — that file carries none and no separate record of them. Other area files:

```markdown
> **Gap:** Android pre-11 (API < 30) devices can't use Device storage (All-files
> access is an API-30 mechanism) — they only get App storage, so their vault is
> not visible in a file manager. *(Android)*
```

**Before recording "X has no UI"**, run the hidden-affordance checklist in `docs/spec/AGENTS.md`;
"no caller I noticed while clicking around" is not evidence. "Exists in core but no caller" is a real
gap; phrase it that way.

Then write the `> **Gap:**` blockquote inline in the area file, next to the requirement it
qualifies, naming the missing symbol or behavior concretely enough that a reader looking at a later
diff can tell whether that diff closed it. Commit it with the spec edit that motivated it.

## Mode C — Closing a gap

1. Verify the behavior actually works NOW, on the platform(s) the gap names — run the app
   (`/verify` has the per-platform playbooks), don't close from code inspection alone. Note the
   date in the replacing line ("verified on the emulator YYYY-MM-DD").
2. Replace the blockquote with the positive behavior line (or delete it if the line above already
   states the requirement), in the same commit that makes the behavior true.

Code evidence is never enough on its own: an implementation can exist and still not work on the
platform the gap names. If it is still broken, keep the gap and reword it to say what is actually
missing now.

## Mode D — Audit pass ("is the spec up to date?")

1. `git log --oneline $(git describe --tags --abbrev=0)..HEAD` → bucket commits by spec area via
   the Mode A table.
2. For each area with behavior-touching commits, diff the spec's claims against the code and any
   QA ledgers in `test-screenshots/*-ledger.md`.
3. Produce a punch list: lines to add / lines now wrong / gaps to open / gaps to close, then
   execute Modes A–C on it.
4. Finish by re-listing the gaps (`rg '> \*\*Gap' docs/spec/`) and confirming every one still
   describes something genuinely missing.
