/* What a page must keep together on paper that print CSS alone cannot see (desktopPrint.css):
 * a heading with the picture under it, a table's header row with its first body row. WebKit
 * ignores `break-after: avoid`, so the print CSS reserves room under such a line (padding a
 * page never cuts, and a negative margin as tall); this measures how much, as `--print-keep`
 * on the line, for one export only. Run once a print is ready, never per keystroke. */
import type { Line } from './lineModel';

/** The widest the note's text column is on paper: Letter, less its 18 mm margins, in CSS px
 *  (A4 is narrower still). Paper never draws a line wider than this. */
export const PAPER_COLUMN = 680;
/** A page holds less than this under a heading: a reserve taller would fit on no page. */
const MOST_KEPT = 800;
export const PRINT_KEEP = '--print-keep';

/** Set each line's print reserve from how `elements` (drawing `lines`) are laid out on
 *  screen; the answer takes them off again. */
export function keepForPrint(lines: readonly Line[], elements: readonly HTMLElement[]): () => void {
  const kept: HTMLElement[] = [];
  const keep = (element: HTMLElement, pixels: number) => {
    element.style.setProperty(PRINT_KEEP, `${Math.ceil(Math.min(pixels, MOST_KEPT))}px`);
    kept.push(element);
  };
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index];
    const element = elements[index];
    if (line.heading) {
      let next = index + 1;
      while (next < lines.length && lines[next].text === '') next++;
      const below = elements[next];
      const pictures = below?.querySelectorAll<HTMLElement>('.atom.image > .picture');
      if (below && pictures?.length) keep(element, pictureReach(element, below, pictures));
    } else if (line.table?.role === 'header') {
      let next = index + 1;
      while (lines[next]?.table?.role === 'delimiter') next++;
      if (lines[next]?.table?.role === 'row') keep(element, rowReach(element, elements[next]));
    }
  }
  return () => {
    for (const element of kept) element.style.removeProperty(PRINT_KEEP);
  };
}

/** From under `heading` to the foot of the picture line `below` on paper: the lines between
 *  as they are, the pictures shrunk as the paper's column shrinks the widest of them. */
function pictureReach(
  heading: HTMLElement,
  below: HTMLElement,
  pictures: NodeListOf<HTMLElement>,
): number {
  const top = heading.getBoundingClientRect().bottom;
  const line = below.getBoundingClientRect();
  const widest = Math.max(...[...pictures].map((picture) => picture.getBoundingClientRect().width));
  const shrink = widest > PAPER_COLUMN ? PAPER_COLUMN / widest : 1;
  return line.top - top + line.height * shrink;
}

/** A body row's height on paper, at most: its cells wrap in a column narrower than the
 *  screen's by the same factor, and a row of one more line besides. */
function rowReach(header: HTMLElement, row: HTMLElement): number {
  const { top, height } = row.getBoundingClientRect();
  const gap = top - header.getBoundingClientRect().bottom;
  const narrower = Math.max(1, row.scrollWidth / PAPER_COLUMN);
  const line = parseFloat(getComputedStyle(row).lineHeight) || 24;
  return gap + height * narrower + line;
}
