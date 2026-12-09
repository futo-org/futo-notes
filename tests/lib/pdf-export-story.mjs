// The PDF export stories' fixtures and readers (tests/desktop-pdf-export-stories.mjs): the
// vault files a run creates and removes, the PDFs it exports through the note menu, and
// poppler's reads of them.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';
import { act, devVault, onRow, read, untilIdle } from './desktop-editor-story.mjs';
import { linkBoxes } from './pdf-link-boxes.mjs';

// Every read below is a poppler tool: refuse before the run touches the app or the vault.
const POPPLER_MISSING = ['pdfinfo', 'pdftotext', 'pdfimages'].filter(
  (tool) => spawnSync(tool, ['-v'], { stdio: 'ignore' }).error?.code === 'ENOENT',
);
if (POPPLER_MISSING.length > 0) {
  throw new Error(
    `${POPPLER_MISSING.join(', ')} not on PATH: install poppler ` +
      '(macOS: brew install poppler; Fedora: dnf install poppler-utils; Debian: apt install poppler-utils)',
  );
}

export const OUT = mkdtempSync(join(tmpdir(), 'futo-pdf-export-'));
const VAULT = devVault();
/** This run's own suffix for every file it writes into the vault: a fixture is created only
 *  where nothing is (`inVault`), so a file of the same name, anyone's, is never truncated or
 *  deleted, and only files this run made are removed. */
export const RUN = randomBytes(4).toString('hex');
export const VAULT_IMAGE = `desktop-pdf-export-story-${RUN}.png`;
/** The keeps story's picture, under a name of its own: the app keeps drawing a picture it loaded
 *  once, so one file rewritten at another size between stories shows the first size in both. */
export const KEEPS_IMAGE = `desktop-pdf-export-keeps-story-${RUN}.png`;
/** The picture two notes show in turn, the second time from the engine's cache. */
export const REUSED_IMAGE = `desktop-pdf-export-reused-story-${RUN}.png`;

/** The vault files this run created, which are the only ones it removes. */
const created = new Set();

/** Create `name` in the vault holding `data`; fails if it is already there. */
export function inVault(name, data) {
  const path = join(VAULT, name);
  writeFileSync(path, data, { flag: 'wx' });
  created.add(path);
  return path;
}

/** Remove `name` from the vault if this run created it. */
export function outOfVault(name) {
  const path = join(VAULT, name);
  if (!created.delete(path)) return;
  rmSync(path, { force: true });
}
/** A size no drawn background of the page shares, so `pdfimages` finds this picture by it. */
export const IMAGE_WIDTH = 123;
export const IMAGE_HEIGHT = 77;

/** A `width`×`height` PNG of one grey. */
export function solidPng(width, height) {
  const chunk = (type, data) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const typed = Buffer.concat([Buffer.from(type), data]);
    const check = Buffer.alloc(4);
    check.writeUInt32BE(crc32(typed));
    return Buffer.concat([length, typed, check]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 0, 0, 0, 0], 8);
  const rows = Buffer.alloc((width + 1) * height, 0x88);
  for (let row = 0; row < height; row++) rows[row * (width + 1)] = 0;
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([
    signature,
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(rows)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

export const poppler = (tool, ...args) => execFileSync(tool, args, { encoding: 'utf8' });
export const info = (pdf) =>
  Object.fromEntries(
    poppler('pdfinfo', pdf)
      .split('\n')
      .map((line) => line.match(/^([^:]+):\s*(.*)$/))
      .filter(Boolean)
      .map(([, key, value]) => [key, value]),
  );
/** One page's text lines, blank ones dropped. */
export const pageLines = (pdf, page) =>
  poppler('pdftotext', '-f', String(page), '-l', String(page), '-layout', pdf, '-')
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '' && line !== '\f');
export const allText = (pdf) => poppler('pdftotext', pdf, '-');
/** Each link annotation as `page URL`, from `pdfinfo -url`'s rows after its header. */
export const linkUrls = (pdf) =>
  poppler('pdfinfo', '-url', pdf)
    .split('\n')
    .slice(1)
    .map((row) => row.trim().split(/\s+/))
    .filter((cells) => cells.length === 3)
    // WebKit on macOS spells a bare host with its root path (`https://a.example/`): one address.
    .map(([page, , url]) => `${page} ${url.replace(/^(https?:\/\/[^/]+)\/$/, '$1')}`);
/** The words under each link annotation's rectangle, as `page URL words`, one per printed line
 *  a link covers (tests/lib/pdf-link-boxes.mjs): where each link sits, not only that it exists.
 *  On Linux, where the export writes the links, they must be readable. Elsewhere a PDF whose
 *  pages or links the reader cannot find (an engine that keeps them in compressed objects)
 *  answers null and says in the output that the rectangles went unchecked: the caller skips its
 *  comparison rather than pass it on values nobody measured. */
export function linkedTexts(pdf) {
  const covered = linkBoxes(pdf);
  if (covered === null && process.platform !== 'linux') {
    console.log(
      `    SKIPPED: link rectangles not checked (${pdf}: no page tree or links readable)`,
    );
    return null;
  }
  assert.ok(covered, 'the link rectangles could not be read');
  return covered;
}

/** `pdf`'s embedded images' sizes, as `pdfimages -list` gives them: `width×height`. */
export const imageSizes = (pdf) =>
  [...poppler('pdfimages', '-list', pdf).matchAll(/\bimage\s+(\d+)\s+(\d+)\b/g)].map(
    ([, width, height]) => `${width}×${height}`,
  );

/** The open note exported through its menu, as a person picks the item, in one batch after
 *  the steps `before`. Every page of it has text: a page with none is a blank print
 *  (WebKitGTK printed every page blank, title too, for a note exported straight after a large
 *  paste). */
export function exported(name, before = []) {
  const path = join(OUT, `${name}.pdf`);
  act('do', [...before, ['ToggleNoteActionsMenu', {}], ['ExportNoteToPdf', { path }]]);
  const pages = Number(info(path).Pages);
  const blank = Array.from({ length: pages }, (_, index) => index + 1).filter(
    (page) => pageLines(path, page).length === 0,
  );
  assert.deepEqual(blank, [], `blank page(s) of ${pages}`);
  return path;
}

/** A note of its own titled `title`, deleted afterwards through its menu. Followed by the
 *  id its title gave it: the harness's scratch note is deleted by the id it was created with. */
export async function inTitledNote(title, run) {
  act('do', 'CreateNote');
  act('do', 'SetTitle', { title });
  await untilIdle();
  const noteId = read('state').note.id;
  assert.equal(noteId, title);
  act('do', 'PlaceCaret', { at: 0 });
  try {
    await run(noteId);
  } finally {
    if (read('state').note?.id === noteId) {
      onRow('OpenNoteContextMenu', { noteId });
      act('do', 'DeleteNote');
      act('do', 'ConfirmDialog');
    } else {
      console.error(`not on "${noteId}" any more: left in the vault`);
    }
  }
}

/** The lines a page shows inside its margins, top to bottom: what `pdftotext -bbox` puts there
 *  less what the page carries clipped past its margins (a box cut at the foot is printed again
 *  whole on the next page, and is not this page's end). */
export function shownLines(pdf, page) {
  const margin = (18 / 25.4) * 72;
  const xml = poppler('pdftotext', '-f', String(page), '-l', String(page), '-bbox', pdf, '-');
  const height = Number(xml.match(/<page width="[\d.]+" height="([\d.]+)"/)[1]);
  const rows = new Map();
  for (const [, top, bottom, word] of xml.matchAll(
    /yMin="([\d.]+)" xMax="[\d.]+" yMax="([\d.]+)">([^<]*)</g,
  )) {
    const [y0, y1] = [Number(top), Number(bottom)];
    if (Math.min(y1, height - margin) - Math.max(y0, margin) < 0.4 * (y1 - y0)) continue;
    const row = Math.round(y0);
    rows.set(row, [...(rows.get(row) ?? []), word]);
  }
  return [...rows.keys()].sort((a, b) => a - b).map((row) => rows.get(row).join(' '));
}

/** Six headings each over a picture of `image`, then fourteen tables, each after filler one
 *  line longer than the last: every heading and header row lands at another height on its page
 *  (on HEAD before the keeps, three headings and two header rows ended pages). */
export function picturesAndTables(image) {
  const filler = (lines) =>
    Array.from({ length: lines }, (_, line) => `Filler line ${line + 1} of ${lines}.`).join('\n\n');
  const table = (n) =>
    [`| Head ${n} | Other |`, '| --- | --- |', `| row ${n} | cell |`, `| row ${n}b | cell |`].join(
      '\n',
    );
  return [
    ...Array.from({ length: 6 }, (_, index) =>
      [filler(2 * index + 1), `## Picture ${index + 1}`, `![grey](${image})`].join('\n\n'),
    ),
    ...Array.from({ length: 14 }, (_, index) => [filler(index + 1), table(index + 1)]),
  ]
    .flat()
    .join('\n\n');
}

/** Remove the run's exported PDFs. */
export const removeExports = () => rmSync(OUT, { recursive: true, force: true });
