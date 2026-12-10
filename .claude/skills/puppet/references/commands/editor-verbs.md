## Editor verbs

`actions` lists the editor verbs this platform has right now (toolbar verbs only while the editor
or a cell is focused). A verb another platform has that iOS lacks answers 501 naming what to use.

**Positions** are UTF-16 offsets into the display text (desktop and iOS). Read them from `doc`,
`show {"text"}` or `state`; never count them from markdown. Prefer text anchors (`Replace
{"find"}`, `Select {"find"}`, `Insert {"after"}`): an anchor cannot go stale.

- **A position is stale after the first edit**, and formatting verbs shift it silently, with a
  200 and a plausible diff. Pass `docVersion` or `expect` with a bare offset. **Line numbers are
  not guarded**: read `doc` between steps, or edit from the bottom up.
- **Desktop counts a list item's marker as one unit** (one `￼`) at the line's start: an item's
  `at` is before its marker and its text starts at `at + 1`. `PlaceCaret`, `Select` and every
  selection count it; `doc`'s `text` and every text anchor (`find`, `after`, `before`, `expect`)
  leave it out.
- **Desktop `do Type` / `do Press` go through the editor's keymaps and input rules** (`# ` makes a
  heading, Enter continues a list), but a key no handler claims moves by `doc` line, not by the
  line as drawn. When the browser's own behaviour is the question (an arrow on a wrapped line,
  `End` on a Mac), use top-level `type` and `press`.
- `AppendLine`, `InsertLine` and `ReplaceLine` are each a paste at the line's end, so `InsertLine`
  after a list item gives a plain line unless the text has its own `- `.
- Typing does not report what it wrote; the receipt's `doc` hunk is the minimal change in the
  saved markdown and can start mid-word. `doc` answers "what does it say now".
