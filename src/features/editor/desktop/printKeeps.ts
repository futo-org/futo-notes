/* What a page must keep together on paper that print CSS alone cannot see (desktopPrint.css):
 * a heading with what is printed under it, however many blank lines down (a picture whole,
 * a code line or table row whole, a paragraph's first row), a table's header row with its
 * first body row. WebKit
 * ignores `break-after: avoid`, so the print CSS reserves room under such a line (padding a
 * page never cuts, and a negative margin as tall); this measures how much, as `--print-keep`
 * on the line, for one export only, from the lines laid out at the paper's width (scaled from
 * the screen's, a wide table's first row that wraps far more on paper was undercounted and a
 * page ended on its header). Run once a print is ready, never per keystroke. */
import type { Line } from './lineModel';

/** The narrowest the note's text column is on paper: A4, less its 18 mm margins, in CSS px
 *  (Letter's is 680). Lines are measured laid out this wide, so what wraps more on A4 is
 *  counted whole, and on Letter the room kept is at most a little more than needed. */
export const PAPER_COLUMN = 657;
/** On the editor while its lines are measured: laid out as on paper (desktopPrint.css). */
export const PRINT_MEASURE = 'print-measure';
/** A page holds less than this under a heading: a reserve taller would fit on no page. */
const MOST_KEPT = 800;
export const PRINT_KEEP = '--print-keep';

/** Set each line's print reserve from how `elements` (drawing `lines`) are laid out at the
 *  paper's width; the answer takes them off again. The editor is laid out at that width only
 *  while it is measured, inside one task: the window never draws it so. */
export function keepForPrint(lines: readonly Line[], elements: readonly HTMLElement[]): () => void {
  const reserves = atPaperWidth(elements[0]?.closest<HTMLElement>('.desktop-editor'), () =>
    measure(lines, elements),
  );
  for (const [element, pixels] of reserves) {
    element.style.setProperty(PRINT_KEEP, `${Math.ceil(Math.min(pixels, MOST_KEPT))}px`);
  }
  return () => {
    for (const [element] of reserves) element.style.removeProperty(PRINT_KEEP);
  };
}

/** `run`'s answer, read with `editor` laid out as wide as the paper's column. */
function atPaperWidth<T>(editor: HTMLElement | null | undefined, run: () => T): T {
  if (!editor) return run();
  const width = editor.style.width;
  editor.classList.add(PRINT_MEASURE);
  editor.style.width = `${PAPER_COLUMN}px`;
  try {
    return run();
  } finally {
    editor.style.width = width;
    editor.classList.remove(PRINT_MEASURE);
  }
}

/** Each line that must keep room under it on paper, and how much. */
function measure(
  lines: readonly Line[],
  elements: readonly HTMLElement[],
): [HTMLElement, number][] {
  const reserves: [HTMLElement, number][] = [];
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index];
    const element = elements[index];
    if (line.heading) {
      const below = firstShownBelow(lines, elements, index);
      if (below === undefined) continue;
      // A table's header row under it moves on with its first row (below): so does the heading.
      const row = lines[below].table?.role === 'header' ? firstBodyRow(lines, below) : undefined;
      const reach = contentReach(element, elements[below]);
      reserves.push([
        element,
        row === undefined ? reach : reach + rowReach(elements[below], elements[row]),
      ]);
    } else if (line.table?.role === 'header') {
      const row = firstBodyRow(lines, index);
      if (row !== undefined) reserves.push([element, rowReach(element, elements[row])]);
    }
  }
  return reserves;
}

/** The first body row of the table whose header row is at `header`, past its delimiter. */
function firstBodyRow(lines: readonly Line[], header: number): number | undefined {
  let next = header + 1;
  while (lines[next]?.table?.role === 'delimiter') next++;
  return lines[next]?.table?.role === 'row' ? next : undefined;
}

/** The first line after `index` that prints something: past blank lines, and past lines the
 *  page draws no height for. */
function firstShownBelow(
  lines: readonly Line[],
  elements: readonly HTMLElement[],
  index: number,
): number | undefined {
  for (let next = index + 1; next < lines.length; next++) {
    if (lines[next].text.trim() === '') continue;
    const element = elements[next];
    if (element && element.getBoundingClientRect().height > 0) return next;
  }
  return undefined;
}

/** From under `heading` to as far down `below` as a page must hold with it: the blank lines
 *  between as they are, then a picture line, a code line or a table row whole (they never
 *  break), or a paragraph's first row (it may break between rows). */
function contentReach(heading: HTMLElement, below: HTMLElement): number {
  const { top, height } = below.getBoundingClientRect();
  const gap = top - heading.getBoundingClientRect().bottom;
  if (below.matches('.code-line, .table-row') || below.querySelector('.atom.image > .picture')) {
    return gap + height;
  }
  const row = parseFloat(getComputedStyle(below).lineHeight) || height;
  return gap + Math.min(row, height);
}

/** A table's first body row under `header`, whole, and a line more: the print's own text
 *  layout may wrap a cell once more than the measure did. */
function rowReach(header: HTMLElement, row: HTMLElement): number {
  const { top, height } = row.getBoundingClientRect();
  const gap = top - header.getBoundingClientRect().bottom;
  const line = parseFloat(getComputedStyle(row).lineHeight) || 24;
  return gap + height + line;
}
