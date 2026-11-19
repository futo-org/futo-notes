// Export to PDF on desktop (docs/spec/list/note-actions.md): the open note as the editor draws
// it, printed by the window's own engine to a paginated PDF. Driven through `ExportNoteToPdf`,
// the note menu's item with `path` standing in for the save dialog, and read back with
// poppler's `pdfinfo`, `pdftotext` and `pdfimages`. Run against this worktree's `just tauri-dev`.
// `node tests/desktop-pdf-export-stories.mjs [filter]` runs the stories whose name holds it.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';
import {
  act,
  devVault,
  finish,
  NOTE_END_KEY,
  onRow,
  pasted,
  read,
  story,
  until,
  untilIdle,
} from './lib/desktop-editor-story.mjs';

const OUT = mkdtempSync(join(tmpdir(), 'futo-pdf-export-'));
const VAULT = devVault();
const VAULT_IMAGE = 'desktop-pdf-export-story.png';
/** A size no drawn background of the page shares, so `pdfimages` finds this picture by it. */
const IMAGE_WIDTH = 123;
const IMAGE_HEIGHT = 77;

/** A `width`×`height` PNG of one grey. */
function solidPng(width, height) {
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

const poppler = (tool, ...args) => execFileSync(tool, args, { encoding: 'utf8' });
const info = (pdf) =>
  Object.fromEntries(
    poppler('pdfinfo', pdf)
      .split('\n')
      .map((line) => line.match(/^([^:]+):\s*(.*)$/))
      .filter(Boolean)
      .map(([, key, value]) => [key, value]),
  );
/** One page's text lines, blank ones dropped. */
const pageLines = (pdf, page) =>
  poppler('pdftotext', '-f', String(page), '-l', String(page), '-layout', pdf, '-')
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '' && line !== '\f');
const allText = (pdf) => poppler('pdftotext', pdf, '-');
/** Each link annotation as `page URL`, from `pdfinfo -url`'s rows after its header. */
const linkUrls = (pdf) =>
  poppler('pdfinfo', '-url', pdf)
    .split('\n')
    .slice(1)
    .map((row) => row.trim().split(/\s+/))
    .filter((cells) => cells.length === 3)
    .map(([page, , url]) => `${page} ${url}`);
/** WebKitGTK's PDF (Skia) writes no link annotations at all, not even for a page's plain
 *  anchors (note-actions.md's Gap); WebView2 (Chromium) writes one per anchor, and so should
 *  WKWebView (macOS, not yet run). */
const ENGINE_WRITES_LINKS = process.platform !== 'linux';

/** The open note exported through its menu, as a person picks the item. */
function exported(name) {
  const path = join(OUT, `${name}.pdf`);
  act('do', [
    ['ToggleNoteActionsMenu', {}],
    ['ExportNoteToPdf', { path }],
  ]);
  return path;
}

/** A note of its own titled `title`, deleted afterwards through its menu. Followed by the
 *  id its title gave it: the harness's scratch note is deleted by the id it was created with. */
async function inTitledNote(title, run) {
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

await story(
  'prints the note as it shows: title first, its draft, no front matter or chrome',
  async () => {
    const noteId = 'Export fixture story';
    const file = join(VAULT, `${noteId}.md`);
    writeFileSync(join(VAULT, VAULT_IMAGE), solidPng(IMAGE_WIDTH, IMAGE_HEIGHT));
    writeFileSync(
      file,
      [
        '---',
        'author: frontmatterauthor',
        '---',
        '# Opening heading',
        '',
        'Body with a [web link](https://example.com/futo-pdf) in it.',
        '',
        '- [ ] open task',
        '- [x] done task',
        '',
        '| One | Two | Three | Four | Five | Six | Seven | Eight | Nine | Ten |',
        '| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |',
        '| a | b | c | d | e | f | g | h | i | j |',
        '',
        '```js',
        'const aVeryLongVariableName = someFunction(argumentOne, argumentTwo, argumentThree);',
        '```',
        '',
        `![grey](${VAULT_IMAGE})`,
        '',
        'Last line.',
        '',
      ].join('\n'),
    );
    try {
      await until(() => read('notes').notes.includes(noteId), 'listed');
      onRow('OpenNote', { noteId });
      // Opening a note leaves the focus where it was (nav.md): the caret goes into the body as
      // a click would put it, or the End key and the typing go wherever the focus was left.
      act('do', 'PlaceCaret', { at: 0 });
      // Typed and exported at once: the PDF holds the draft, saved or not. The picture is not
      // waited for: the export loads every picture itself, near the pane or not.
      act('press', { key: NOTE_END_KEY });
      act('do', 'Type', { text: ' draft words at the end' });
      const pdf = exported('fixture');

      assert.equal(info(pdf).Title, noteId);
      assert.equal(pageLines(pdf, 1)[0], noteId);
      const text = allText(pdf);
      assert.match(text, /Last line\.\s+draft words at the end/);
      assert.match(text, /Opening heading/);
      assert.match(text, /web link/);
      // The link is clickable: an annotation on page 1 to its address as written. On Linux the
      // engine writes none, and the day it does this fails so the Gap gets closed.
      assert.deepEqual(
        linkUrls(pdf),
        ENGINE_WRITES_LINKS ? ['1 https://example.com/futo-pdf'] : [],
        ENGINE_WRITES_LINKS
          ? 'the web link is a link annotation'
          : 'WebKitGTK now writes link annotations: close the Gap in note-actions.md',
      );
      assert.match(text, /argumentThree/, 'the long code line printed whole');
      assert.match(text, /\bTen\b/, 'the wide table fits the page');
      assert.doesNotMatch(text, /frontmatterauthor|author:/, 'the front matter printed');
      assert.doesNotMatch(text, /\bTag\b/, "the tag bar's Add tag printed");
      assert.doesNotMatch(text, /Copy code/);
      assert.match(
        poppler('pdfimages', '-list', pdf),
        new RegExp(`\\bimage\\s+${IMAGE_WIDTH}\\s+${IMAGE_HEIGHT}\\b`),
        'the picture is embedded',
      );
    } finally {
      if (read('state').note?.id === noteId) {
        onRow('OpenNoteContextMenu', { noteId });
        act('do', 'DeleteNote');
        act('do', 'ConfirmDialog');
      }
      rmSync(join(VAULT, VAULT_IMAGE), { force: true });
    }
  },
);

await story('a long note runs onto more pages, and no page ends on a heading', () =>
  inTitledNote('Export long story', async () => {
    const sections = Array.from({ length: 30 }, (_, index) =>
      [
        `## Section ${index + 1}`,
        '',
        `Paragraph ${index + 1} has enough words in it to fill a line or two of the page, and`,
        'then a little more so that headings land at different heights on each page.',
        '',
      ].join('\n'),
    );
    pasted(sections.join('\n'));
    await untilIdle();
    const pdf = exported('long');
    const pages = Number(info(pdf).Pages);
    assert.ok(pages > 1, `${pages} page(s)`);
    for (let page = 1; page <= pages; page++) {
      const last = pageLines(pdf, page).at(-1);
      assert.doesNotMatch(last ?? '', /^Section \d+$/, `page ${page} ends on a heading`);
    }
  }),
);

await story('an empty note prints one page holding only its title', () =>
  inTitledNote('Export empty story', async () => {
    const pdf = exported('empty');
    assert.equal(info(pdf).Pages, '1');
    assert.deepEqual(pageLines(pdf, 1), ['Export empty story']);
  }),
);

await story('refuses a path where a file already is, and leaves that file alone', () =>
  inTitledNote('Export refusal story', async () => {
    const path = join(OUT, 'taken.pdf');
    writeFileSync(path, 'not a pdf');
    assert.throws(
      () =>
        act('do', [
          ['ToggleNoteActionsMenu', {}],
          ['ExportNoteToPdf', { path }],
        ]),
      /already exists/,
    );
    assert.equal(execFileSync('cat', [path], { encoding: 'utf8' }), 'not a pdf');
  }),
);

rmSync(OUT, { recursive: true, force: true });
finish('PDF export stories');
