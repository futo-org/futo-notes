/* Whether the page draws the engine's reading of the note: `state`'s `error`, and what `doc`
 * refuses on. The page's lines against the engine's projection, then the line elements on
 * screen against a fresh draw of their lines (an input method's composition leads while it
 * lasts). A large note is checked around the screen and the selection, and says so. */
import type { Engine } from '$features/editor/desktop/engine';
import { drawnLineDrift, lineModelDrift } from '$features/editor/desktop/lineDrift';
import { LineModel, utf8Length, type Line } from '$features/editor/desktop/lineModel';
import type { EditorView } from '$features/editor/desktop/view';
import { textLinesOnScreen } from './puppetTextLines';

/** Past this many display bytes the engine's whole projection (some 30 bytes of JSON a byte of
 *  note) and the garbage it leaves outlast the bridge's 5 s: a 3.2 MB note's `state` answered
 *  in 0.6 s to 10 s in WebKitGTK, its projection 95 MB of JSON. */
export const WHOLE_NOTE_BYTES = 512 * 1024;
/** Lines checked either side of the screen and of each end of the selection, past that size. */
export const AROUND = 50;

export const BOUNDED_CHECK =
  `the note is over ${WHOLE_NOTE_BYTES / 1024} KB: its lines are checked within ${AROUND} of ` +
  `the screen and of the selection, and its length whole, as the whole-note check outlasts ` +
  `the bridge's 5 s`;

export interface DriftCheck {
  /** Why the page does not draw the engine's reading of the note, or null. */
  drift: string | null;
  /** What was left unchecked and why, when not every line was checked. */
  bounded?: string;
}

export function drawnDrift(view: EditorView): DriftCheck {
  const engine = view.currentEngine();
  const model = view.lineModel();
  if (!engine || !model) return { drift: null };
  const length = engine.displayLength();
  const whole = length <= WHOLE_NOTE_BYTES;
  const scope = whole ? {} : { bounded: BOUNDED_CHECK };
  const lines = whole
    ? wholeNoteDrift(view, engine, model.lines)
    : boundedDrift(view, engine, model.lines, length);
  if (lines || view.isComposing()) return { drift: lines, ...scope };
  const onScreen = textLinesOnScreen(view);
  const [from, to] = onScreen ? [onScreen.first - 1, onScreen.last] : [0, 0];
  return { drift: drawnLineDrift(view.lineElements(), model.lines, from, to), ...scope };
}

function wholeNoteDrift(view: EditorView, engine: Engine, lines: readonly Line[]): string | null {
  const read = LineModel.from(engine.projectAll()).lines;
  view.typedWikilink.leaveOutOf(read);
  return lineModelDrift(lines, read);
}

/** The note's length, then the lines around the screen and the selection. */
function boundedDrift(
  view: EditorView,
  engine: Engine,
  lines: readonly Line[],
  length: number,
): string | null {
  const last = lines[lines.length - 1];
  const shown = last.byteStart + utf8Length(last.text);
  if (shown !== length)
    return `the page's lines hold ${shown} display bytes, the engine's ${length}`;
  for (const [from, to] of linesToCheck(view, lines.length)) {
    const drift = lineModelDrift(
      lines.slice(from, to),
      engineLines(view, engine, lines, from, to),
      from,
    );
    if (drift) return drift;
  }
  return null;
}

/** Lines `from` to `to` as the engine reads them, read with the line either side of them, whose
 *  blocks their gaps depend on (blockNeighbours.ts). */
export function engineLines(
  view: EditorView,
  engine: Engine,
  lines: readonly Line[],
  from: number,
  to: number,
): Line[] {
  const first = Math.max(from - 1, 0);
  const last = lines[Math.min(to + 1, lines.length) - 1];
  const end = last.byteStart + utf8Length(last.text);
  const slice = engine.project({ start: lines[first].byteStart, end });
  const read = LineModel.from(slice, lines[first].start).lines;
  view.typedWikilink.leaveOutOf(read);
  return read.slice(from - first, to - first);
}

/** The line ranges within `AROUND` of the lines on screen and of the selection's ends, in
 *  order, overlapping ones joined. */
function linesToCheck(view: EditorView, count: number): [number, number][] {
  const around = (from: number, to: number): [number, number] => [
    Math.max(from - AROUND, 0),
    Math.min(to + AROUND, count),
  ];
  const ranges: [number, number][] = [];
  const onScreen = textLinesOnScreen(view);
  if (onScreen) ranges.push(around(onScreen.first - 1, onScreen.last));
  const selection = view.selection.range();
  for (const offset of selection ? [selection.start, selection.end] : []) {
    const line = view.lineAt(offset);
    ranges.push(around(line, line + 1));
  }
  ranges.sort((one, other) => one[0] - other[0]);
  const joined: [number, number][] = [];
  for (const range of ranges) {
    const previous = joined[joined.length - 1];
    if (previous && range[0] <= previous[1]) previous[1] = Math.max(previous[1], range[1]);
    else joined.push([...range]);
  }
  return joined;
}
