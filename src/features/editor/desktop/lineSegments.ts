import type { Line } from './lineModel';
import { atomClass } from './atomElements';
import { pictureOf } from './pictureElements';
import { classedRuns, type ClassedRun } from './lineLinks';

/** A piece of a line drawn alike: plain text, one classed run (a span classed by its formats
 *  and `link`: lineLinks.ts `classedRuns`; on a code line, by its syntax colour's token
 *  classes), one atom (an element holding the atom's text) or the `<br>` that gives a line
 *  with no text of its own its row. A run of a link that opens outside the app is an anchor
 *  with its `href` instead of a span, so a printed PDF links to it; the editor never lets the
 *  page follow it (view.ts). */
export interface Segment {
  kind: 'text' | 'run' | 'atom' | 'break';
  text: string;
  className: string;
  href?: string;
}

const BREAK: Segment = { kind: 'break', text: '', className: '' };

/** The pieces `line` is drawn in: its text cut at every run's and atom's edge. A line with no
 *  text, or only a list marker (drawn out of the text's flow), ends in a break. */
export function segmentsOf(line: Line): Segment[] {
  const { text, atoms } = line;
  // A code line's text is literal (no formats or links): its runs are its syntax colours.
  const runs: readonly ClassedRun[] = line.code ? line.colours : classedRuns(line);
  if (runs.length === 0 && atoms.length === 0) return text === '' ? [BREAK] : [plain(text)];
  const segments: Segment[] = [];
  let at = 0;
  let run = 0;
  for (const atom of [...atoms, null]) {
    const stop = atom ? atom.start : text.length;
    for (; run < runs.length && runs[run].start < stop; run++) {
      const { start, end, className, href } = runs[run];
      const from = Math.max(start, at);
      if (from > at) segments.push(plain(text.slice(at, from)));
      const to = Math.min(end, stop);
      if (to > from) {
        const segment: Segment = { kind: 'run', text: text.slice(from, to), className };
        if (href) segment.href = href;
        segments.push(segment);
      }
      at = Math.max(at, to);
      if (end > stop) break;
    }
    if (stop > at) segments.push(plain(text.slice(at, stop)));
    if (!atom) break;
    // A wikilink's label takes the formats of the run around it, as a link's label does.
    const around = atom.kind === 'Wikilink' ? runs[run] : undefined;
    const formats =
      around && around.start <= atom.start && around.end >= atom.end ? ` ${around.className}` : '';
    const className = atomClass(atom, line.list) + formats;
    segments.push({ kind: 'atom', text: text.slice(atom.start, atom.end), className });
    at = atom.end;
    // A run cut by the atom goes on after it.
    while (run < runs.length && runs[run].end <= at) run++;
  }
  const last = atoms[atoms.length - 1];
  if (last?.kind === 'ListMarker' && last.end === text.length) segments.push(BREAK);
  return segments;
}

function plain(text: string): Segment {
  return { kind: 'text', text, className: '' };
}

/** The text node `node` draws `segment` in, if it is that kind of node: a break has none. An
 *  image atom's element holds its picture after its text (pictureElements.ts). */
export function textOf(node: ChildNode, segment: Segment): Text | null {
  if (segment.kind === 'text') return node instanceof Text ? node : null;
  if (segment.kind === 'break') return null;
  if (!(node instanceof HTMLElement)) return null;
  const text = node.firstChild;
  const element = segment.href
    ? node instanceof HTMLAnchorElement && node.getAttribute('href') === segment.href
    : node instanceof HTMLSpanElement;
  return element &&
    node.className === segment.className &&
    text instanceof Text &&
    (node.childNodes.length === 1 || (node.childNodes.length === 2 && !!pictureOf(node)))
    ? text
    : null;
}

/** Whether `node` already draws `segment` as it is. */
export function draws(node: ChildNode, segment: Segment): boolean {
  if (segment.kind === 'break') return node instanceof HTMLBRElement;
  return textOf(node, segment)?.data === segment.text;
}

/** A new node drawing `segment`. */
export function createSegment(segment: Segment): Node {
  if (segment.kind === 'break') return document.createElement('br');
  const text = document.createTextNode(segment.text);
  if (segment.kind === 'text') return text;
  const element = document.createElement(segment.href ? 'a' : 'span');
  element.className = segment.className;
  if (segment.href) {
    element.setAttribute('href', segment.href);
    // A press on it is a click on the text (linkPress.ts), never the start of a link's drag,
    // and it is never a stop of its own for Tab (in a read-only note, where it could be one).
    element.draggable = false;
    element.tabIndex = -1;
  }
  element.append(text);
  return element;
}
