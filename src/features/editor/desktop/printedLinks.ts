import type { PrintedLink } from '$lib/platform/tauri/exportPdf';

/** How much of the text beside a link is sent along to tell it from the same words printed
 *  elsewhere, in characters. */
const CONTEXT = 32;

/** The web links the desktop editor in `root` prints, in document order: each anchor's text
 *  and address (lineSegments.ts draws a link that opens outside the app as one). Front matter
 *  is not printed (desktopPrint.css), so its lines' are left out; the print stylesheet hides
 *  nothing else that holds an anchor. A link drawn as several anchors (`[**bo**ld](…)`, one
 *  per format) is one link.
 *
 *  Each carries the text printed just before and after it in its line or table cell, so the
 *  PDF's text is searched for the link where it stands, not for the same words earlier
 *  (apps/tauri/src-tauri/src/pdf_export/link_annotations): up to `CONTEXT` characters, cut at
 *  an atom (a wikilink, a list marker, a checkbox: printed otherwise than its text), and
 *  starting (ending) with a line break where it reaches the line's edge, or a space where it
 *  reaches a table cell's: the next cell prints on the same line, past a gap. */
export function printedLinks(root: ParentNode): PrintedLink[] {
  const links: PrintedLink[] = [];
  let previous: HTMLAnchorElement | null = null;
  for (const anchor of root.querySelectorAll<HTMLAnchorElement>('.desktop-editor a[href]')) {
    if (anchor.closest('.line.metadata')) continue;
    const url = anchor.getAttribute('href') ?? '';
    const text = anchor.textContent ?? '';
    const last = links[links.length - 1];
    if (last && previous && anchor.previousSibling === previous && last.url === url) {
      last.text += text;
      last.after = besideAnchor(anchor, 'after');
    } else {
      links.push({
        text,
        url,
        before: besideAnchor(anchor, 'before'),
        after: besideAnchor(anchor, 'after'),
      });
    }
    previous = anchor;
  }
  return links;
}

/** The text printed on `side` of `anchor` in its table cell or line (see `printedLinks`). */
function besideAnchor(anchor: HTMLAnchorElement, side: 'before' | 'after'): string {
  const container = anchor.closest('.table-cell, .line');
  if (!container) return '';
  const range = document.createRange();
  range.selectNodeContents(container);
  // The nearest atom on that side, in document order.
  const atoms = [...container.querySelectorAll('.atom')];
  const preceding = atoms.filter(
    (element) => element.compareDocumentPosition(anchor) & Node.DOCUMENT_POSITION_FOLLOWING,
  );
  const atom: Element | undefined =
    side === 'before'
      ? preceding[preceding.length - 1]
      : atoms.find(
          (element) => element.compareDocumentPosition(anchor) & Node.DOCUMENT_POSITION_PRECEDING,
        );
  if (side === 'before') {
    range.setEndBefore(anchor);
    if (atom) range.setStartAfter(atom);
  } else {
    range.setStartAfter(anchor);
    if (atom) range.setEndBefore(atom);
  }
  const characters = Array.from(range.toString());
  const edge = atom || characters.length > CONTEXT ? '' : container.matches('.line') ? '\n' : ' ';
  if (side === 'before') return edge + characters.slice(-CONTEXT).join('');
  return characters.slice(0, CONTEXT).join('') + edge;
}
