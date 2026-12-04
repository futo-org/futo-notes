import type { Line } from './lineModel';
import { atomClass } from './atomElements';
import { externalLinkUrl } from './engine';
import { pictureOf } from './pictureElements';
import { classedRuns, type ClassedRun } from './lineLinks';

/** A piece of a line drawn alike: plain text, one classed run (a span classed by its formats
 *  and `link`: lineLinks.ts `classedRuns`; on a code line, by its syntax colour's token
 *  classes), one atom (an element holding the atom's text) or the `<br>` that gives a line
 *  with no text of its own its row. A link's run is an anchor holding its destination as
 *  written, with no `href`: on screen it is no link of the page's to follow, and drawing it
 *  asks nothing of the engine. Only an export gives the anchors of links that open outside the
 *  app their `href`, for as long as it prints (`anchorsForPrint`), so the PDF links them. */
export interface Segment {
  kind: 'text' | 'run' | 'atom' | 'break';
  text: string;
  className: string;
  destination?: string;
}

/** On a link's anchor: its destination as written. */
const DESTINATION = 'data-destination';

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
      const { start, end, className, destination } = runs[run];
      const from = Math.max(start, at);
      if (from > at) segments.push(plain(text.slice(at, from)));
      const to = Math.min(end, stop);
      if (to > from) {
        const segment: Segment = { kind: 'run', text: text.slice(from, to), className };
        if (destination !== undefined) segment.destination = destination;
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
  const element =
    segment.destination !== undefined
      ? node instanceof HTMLAnchorElement && node.getAttribute(DESTINATION) === segment.destination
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
  const link = segment.destination !== undefined;
  const element = document.createElement(link ? 'a' : 'span');
  element.className = segment.className;
  if (link) element.setAttribute(DESTINATION, segment.destination!);
  element.append(text);
  return element;
}

/** Give each link anchor in `root` that opens outside the app (the engine's
 *  `external_link_url`) its address as written, as its `href`, for a print: the printed PDF
 *  links it. While it has one, a press on it is a click on the text (linkPress.ts), never the
 *  start of a link's drag. It gets no `tabindex`: that would make it a focus target of its own
 *  inside the editor, and a right click on it would take the focus from the note. Answers what
 *  takes them off again, once the export is over. */
export function anchorsForPrint(root: ParentNode): () => void {
  const given: HTMLAnchorElement[] = [];
  for (const anchor of root.querySelectorAll<HTMLAnchorElement>(`a[${DESTINATION}]`)) {
    const href = externalLinkUrl(anchor.getAttribute(DESTINATION)!);
    if (href === null) continue;
    anchor.setAttribute('href', href);
    anchor.draggable = false;
    given.push(anchor);
  }
  return () => {
    for (const anchor of given) {
      anchor.removeAttribute('href');
      anchor.removeAttribute('draggable');
    }
  };
}
