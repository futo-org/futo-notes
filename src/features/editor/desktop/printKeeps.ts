/* What a page must keep together on paper that print CSS alone cannot see (desktopPrint.css):
 * a heading with what is printed under it, however many blank lines down (a picture whole,
 * a code line or table row whole, a paragraph's first row), a table's header row with its
 * first body row. WebKit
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
      const below = firstShownBelow(lines, elements, index);
      if (below) keep(element, contentReach(element, below));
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

/** The first line after `index` that prints something: past blank lines, and past lines the
 *  page draws no height for. */
function firstShownBelow(
  lines: readonly Line[],
  elements: readonly HTMLElement[],
  index: number,
): HTMLElement | undefined {
  for (let next = index + 1; next < lines.length; next++) {
    if (lines[next].text.trim() === '') continue;
    const element = elements[next];
    if (element && element.getBoundingClientRect().height > 0) return element;
  }
  return undefined;
}

/** From under `heading` to as far down `below` as a page must hold with it, on paper: the
 *  blank lines between as they are, then a picture line whole (shrunk as the paper's column
 *  shrinks the widest picture), a code line or table row whole (they never break; widened
 *  as rowReach widens a row), or a paragraph's first row (it may break between rows). */
function contentReach(heading: HTMLElement, below: HTMLElement): number {
  const gap = below.getBoundingClientRect().top - heading.getBoundingClientRect().bottom;
  const pictures = below.querySelectorAll<HTMLElement>('.atom.image > .picture');
  if (pictures.length) return gap + pictureHeight(below, pictures);
  const { height } = below.getBoundingClientRect();
  if (below.matches('.code-line, .table-row')) {
    return gap + height * Math.max(1, below.scrollWidth / PAPER_COLUMN);
  }
  const row = parseFloat(getComputedStyle(below).lineHeight) || height;
  return gap + Math.min(row, height);
}

/** The picture line `below` on paper: shrunk as the paper's column shrinks the widest of its
 *  pictures. */
function pictureHeight(below: HTMLElement, pictures: NodeListOf<HTMLElement>): number {
  const widest = Math.max(...[...pictures].map((picture) => picture.getBoundingClientRect().width));
  const shrink = widest > PAPER_COLUMN ? PAPER_COLUMN / widest : 1;
  return below.getBoundingClientRect().height * shrink;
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
