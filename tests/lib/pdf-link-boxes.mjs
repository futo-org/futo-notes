// Where each link annotation of a PDF sits, read back as the words under it: the PDF stories'
// check that a link covers its own words and nothing else. Poppler lists a PDF's links
// (`pdfinfo -url`) but not their rectangles, and `pdftohtml -xml` marks a link only on a text
// run wholly inside one, so a link over one word of a sentence never shows there. This reads
// the rectangles from the file itself and the words from `pdftotext -bbox`.
//
// It reads plain (uncompressed) objects, the last definition of each winning, as an
// incremental update leaves them: what WebKitGTK's PDF with the export's links appended
// (pdf_export/link_annotations.rs) holds, and what macOS's print writes, which puts a page's
// `/Annots`, a link's `/A` and its `/URI` behind references. A PDF keeping its pages or links
// in compressed object streams answers `null`, so a caller can say the check did not run
// rather than pass it.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

/** Each object's last definition: number → its text. */
function objects(pdf) {
  const raw = readFileSync(pdf).toString('latin1');
  const found = new Map();
  for (const [, number, body] of raw.matchAll(/(?:^|[\r\n\s])(\d+) 0 obj\b([\s\S]*?)endobj/g)) {
    found.set(Number(number), body);
  }
  return found;
}

const refs = (text) => [...(text ?? '').matchAll(/(\d+) 0 R/g)].map(([, number]) => Number(number));

/** `key`'s value in the object `body`, `pattern` matched where it is written: inline, or the
 *  object a reference there names (`/URI 17 0 R`). */
function value(all, body, key, pattern) {
  const reference = body?.match(new RegExp(`/${key}\\s*(\\d+) 0 R`));
  if (reference) return all.get(Number(reference[1]))?.match(new RegExp(`^\\s*${pattern}`))?.[1];
  return body?.match(new RegExp(`/${key}\\s*${pattern}`))?.[1];
}
const ARRAY = '\\[([^\\]]*)\\]';
const STRING = '\\(((?:\\\\.|[^\\\\)])*)\\)';

/** The page objects in reading order, from the root `/Pages` node down. */
function pages(all) {
  const isPages = (body) => /\/Type\s*\/Pages\b/.test(body);
  const root = [...all.entries()].find(([, body]) => isPages(body) && !/\/Parent\b/.test(body));
  if (!root) return null;
  const order = [];
  const walk = (number) => {
    const body = all.get(number) ?? '';
    if (isPages(body)) refs(body.match(/\/Kids\s*\[([^\]]*)\]/)?.[1]).forEach(walk);
    else order.push(body);
  };
  walk(root[0]);
  return order;
}

/** A `/Link`'s rectangle and address, or null for another annotation. */
function link(all, body) {
  if (!/\/Subtype\s*\/Link\b/.test(body ?? '')) return null;
  const rect = body
    .match(/\/Rect\s*\[([^\]]*)\]/)?.[1]
    .trim()
    .split(/\s+/)
    .map(Number);
  const action = value(all, body, 'A', '(<<[\\s\\S]*?>>)');
  const uri = value(all, action, 'URI', STRING)?.replace(/\\(.)/g, '$1');
  return rect?.length === 4 && uri !== undefined ? { rect, uri } : null;
}

/** One page's words with their boxes, top-left origin, and the page's height. */
function words(pdf, page) {
  const xml = execFileSync(
    'pdftotext',
    ['-f', String(page), '-l', String(page), '-bbox', pdf, '-'],
    { encoding: 'utf8' },
  );
  const height = Number(xml.match(/<page width="[\d.]+" height="([\d.]+)"/)?.[1]);
  const list = [
    ...xml.matchAll(/xMin="([\d.]+)" yMin="([\d.]+)" xMax="([\d.]+)" yMax="([\d.]+)">([^<]*)</g),
  ].map(([, x0, y0, x1, y1, text]) => ({ box: [x0, y0, x1, y1].map(Number), text }));
  return { height, list };
}

/** Each link annotation as `page URL line`: the printed line its rectangle is on, the words
 *  whose centre is inside it in brackets (`Read the [docs] here.`), on its page (1-based), so
 *  the same word linked elsewhere on the page reads otherwise. Null when the PDF's objects
 *  cannot be read plainly. */
export function linkBoxes(pdf) {
  const all = objects(pdf);
  const order = pages(all);
  if (!order) return null;
  const covered = [];
  order.forEach((body, index) => {
    const links = refs(value(all, body, 'Annots', ARRAY))
      .map((number) => link(all, all.get(number)))
      .filter(Boolean);
    if (links.length === 0) return;
    const { height, list } = words(pdf, index + 1);
    for (const { rect, uri } of links) {
      const [left, bottom, right, top] = rect;
      const inside = ({ box: [x0, y0, x1, y1] }) => {
        const [x, y] = [(x0 + x1) / 2, height - (y0 + y1) / 2];
        return x > left && x < right && y > bottom && y < top;
      };
      const first = list.find(inside);
      // The words of its line: a baseline shared to within a point.
      const line = first ? list.filter(({ box }) => Math.abs(box[3] - first.box[3]) < 1) : [];
      const shown = line
        .map((word) => (inside(word) ? `[${word.text}]` : word.text))
        .join(' ')
        .replace(/\] \[/g, ' ');
      covered.push(`${index + 1} ${uri} ${shown}`);
    }
  });
  return covered;
}
