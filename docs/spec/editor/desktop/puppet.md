### Desktop editor: what Puppet drives and reads _(desktop)_

Puppet (`just puppet`) is the debug-build driver of the desktop editor
([editing.md](editing.md)); none of this ships in a release build.

- Puppet drives it with the same verbs as the other editors (`Type`, `Press`, `Select`,
  `PlaceCaret`, `Copy`, `Cut`, `Paste`, `Undo`, `Redo`) in display UTF-16 offsets, plus `PasteAndMatchStyle`,
  and with real mouse input (`click` with `count` and `shift`, `drag` with a `path` out and
  back, `count` 2 for a double-click drag, and moves past the window while held); `show
{"text"}` says where text on a line draws, so a gesture can aim at it, and the formats
  the page draws it in, piece by piece (`plain`, `bold+italic`);
  both pastes take the agent's own clipboard (`clipboard {"text","html"}`), never the OS one.
  `doc` lists every display line, its kind as drawn (blocks.md), and the note's source; `state.editor` adds the drawn caret,
  `flag` (the marks the caret's flag holds, drawn or not), `idle` (every edit acknowledged by the host and written) and `typing` (the keystroke
  timings). →
  src/app/puppet/puppetTextEditor.ts
- While the page's lines differ from the engine's whole projection, or a line on screen from
  a fresh draw of it, Puppet's `doc` refuses and `state.editor` carries an `error`. Past
  512 KB of display text the whole projection outlasts the bridge's 5 s, so Puppet compares the
  note's length and the lines within 50 of the screen and of the selection's ends, and says so:
  `state.editor.errorScope`, and `doc`'s `checked` line. → src/app/puppet/puppetDrift.ts
  `drawnDrift`, puppetDrift.test.ts
