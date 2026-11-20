// Export to PDF on desktop (docs/spec/list/note-actions.md): the open note as the editor draws
// it, printed by the window's own engine to a paginated PDF. Driven through `ExportNoteToPdf`,
// the note menu's item with `path` standing in for the save dialog, and read back with
// poppler's `pdfinfo`, `pdftotext` and `pdfimages`. Run against this worktree's `just tauri-dev`.
// `node tests/desktop-pdf-export-stories.mjs [filter]` runs the stories whose name holds it.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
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
import { linkBoxes } from './lib/pdf-link-boxes.mjs';

const OUT = mkdtempSync(join(tmpdir(), 'futo-pdf-export-'));
const VAULT = devVault();
/** This run's own suffix for every file it writes into the vault: a fixture is created only
 *  where nothing is (`inVault`), so a file of the same name, anyone's, is never truncated or
 *  deleted, and only files this run made are removed. */
const RUN = randomBytes(4).toString('hex');
const VAULT_IMAGE = `desktop-pdf-export-story-${RUN}.png`;
/** The keeps story's picture, under a name of its own: the app keeps drawing a picture it loaded
 *  once, so one file rewritten at another size between stories shows the first size in both. */
const KEEPS_IMAGE = `desktop-pdf-export-keeps-story-${RUN}.png`;
/** The picture two notes show in turn, the second time from the engine's cache. */
const REUSED_IMAGE = `desktop-pdf-export-reused-story-${RUN}.png`;

/** The vault files this run created, which are the only ones it removes. */
const created = new Set();

/** Create `name` in the vault holding `data`; fails if it is already there. */
function inVault(name, data) {
  const path = join(VAULT, name);
  writeFileSync(path, data, { flag: 'wx' });
  created.add(path);
  return path;
}

/** Remove `name` from the vault if this run created it. */
function outOfVault(name) {
  const path = join(VAULT, name);
  if (!created.delete(path)) return;
  rmSync(path, { force: true });
}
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
/** The words under each link annotation's rectangle, as `page URL words`, one per printed line
 *  a link covers (tests/lib/pdf-link-boxes.mjs): where each link sits, not only that it exists.
 *  On Linux, where the export writes the links, they must be readable; an engine that writes
 *  its own in compressed objects skips the check, said so in the output. */
function linkedTexts(pdf, expected) {
  const covered = linkBoxes(pdf);
  if (covered === null && process.platform !== 'linux') {
    console.log('    (link rectangles not checked: the PDF keeps them compressed)');
    return expected;
  }
  assert.ok(covered, 'the link rectangles could not be read');
  return covered;
}

/** `pdf`'s embedded images' sizes, as `pdfimages -list` gives them: `width×height`. */
const imageSizes = (pdf) =>
  [...poppler('pdfimages', '-list', pdf).matchAll(/\bimage\s+(\d+)\s+(\d+)\b/g)].map(
    ([, width, height]) => `${width}×${height}`,
  );

/** The open note exported through its menu, as a person picks the item. Every page of it has
 *  text: a page with none is a blank print (WebKitGTK printed every page blank, title too,
 *  for a note exported straight after a large paste). */
function exported(name) {
  const path = join(OUT, `${name}.pdf`);
  act('do', [
    ['ToggleNoteActionsMenu', {}],
    ['ExportNoteToPdf', { path }],
  ]);
  const pages = Number(info(path).Pages);
  const blank = Array.from({ length: pages }, (_, index) => index + 1).filter(
    (page) => pageLines(path, page).length === 0,
  );
  assert.deepEqual(blank, [], `blank page(s) of ${pages}`);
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
    const noteId = `Export fixture story ${RUN}`;
    inVault(VAULT_IMAGE, solidPng(IMAGE_WIDTH, IMAGE_HEIGHT));
    inVault(
      `${noteId}.md`,
      [
        '---',
        'author: frontmatterauthor',
        '---',
        '# Opening heading',
        '',
        'Body with a [web link](https://example.com/futo-pdf) in it.',
        '',
        'The web link again, unlinked, then the address https://example.com/bare as typed.',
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
      // Each link is clickable: an annotation on page 1 to its address as written, once. On
      // Linux the export adds them itself (WebKitGTK writes none), where each link is printed.
      assert.deepEqual(
        linkUrls(pdf),
        ['1 https://example.com/futo-pdf', '1 https://example.com/bare'],
        'each web link is one link annotation',
      );
      // Over the link's own words, not the same words printed unlinked on the next line.
      const links = [
        '1 https://example.com/futo-pdf Body with a [web link] in it.',
        '1 https://example.com/bare The web link again, unlinked, then the address [https://example.com/bare] as typed.',
      ];
      assert.deepEqual(linkedTexts(pdf, links), links);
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
      // Deleted through its menu above; this takes it off disk only if that never ran.
      outOfVault(`${noteId}.md`);
      outOfVault(VAULT_IMAGE);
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

/** The lines a page shows inside its margins, top to bottom: what `pdftotext -bbox` puts there
 *  less what the page carries clipped past its margins (a box cut at the foot is printed again
 *  whole on the next page, and is not this page's end). */
function shownLines(pdf, page) {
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
function picturesAndTables(image) {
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

await story('a heading over a picture and a table header row never end a page', async () => {
  inVault(KEEPS_IMAGE, solidPng(900, 420));
  try {
    await inTitledNote('Export keeps story', async () => {
      pasted(picturesAndTables(KEEPS_IMAGE));
      await untilIdle();
      // Exported straight after the paste, as a person would: no page of it is blank.
      const pdf = exported('keeps');
      const pages = Number(info(pdf).Pages);
      assert.ok(pages > 3, `${pages} page(s)`);
      for (let page = 1; page < pages; page++) {
        const last = shownLines(pdf, page).at(-1);
        assert.ok(last, `page ${page} shows nothing`);
        assert.doesNotMatch(
          last,
          /^(Picture \d+|Head \d+ Other)$/,
          `page ${page} ends on "${last}"`,
        );
      }
    });
  } finally {
    outOfVault(KEEPS_IMAGE);
  }
});

await story('a heading over more than four blank lines never ends a page', () =>
  inTitledNote('Export blank keeps story', async () => {
    // Each heading after filler one line longer than the last, so one lands at every height on
    // its page, then six blank lines: the print CSS alone keeps four under a heading (before
    // printKeeps measured them, three of the 24 headings ended a page).
    const sections = Array.from({ length: 24 }, (_, index) =>
      [
        Array.from({ length: index + 1 }, (_, line) => `Filler ${index + 1}.${line + 1}.`).join(
          '\n',
        ),
        `## Gap heading ${index + 1}\n\n\n\n\n\n\nAfter gap ${index + 1}.`,
      ].join('\n\n'),
    );
    pasted(sections.join('\n\n'));
    await untilIdle();
    const pdf = exported('blank-keeps');
    const pages = Number(info(pdf).Pages);
    assert.ok(pages > 3, `${pages} page(s)`);
    for (let page = 1; page < pages; page++) {
      const last = shownLines(pdf, page).at(-1);
      assert.ok(last, `page ${page} shows nothing`);
      assert.doesNotMatch(last, /^Gap heading \d+$/, `page ${page} ends on "${last}"`);
    }
  }),
);

await story('a note showing pictures the app loaded before prints them', async () => {
  // The second note's pictures come from the engine's cache, complete the moment they are
  // given their address and their load events a moment later: those used to land in the middle
  // of the print, which then drew nothing on any page.
  inVault(REUSED_IMAGE, solidPng(900, 420));
  try {
    for (const title of ['Export pictures first story', 'Export pictures again story']) {
      await inTitledNote(title, async () => {
        pasted(picturesAndTables(REUSED_IMAGE));
        await untilIdle();
        const pdf = exported(title);
        assert.match(allText(pdf), /row 14b/);
        // Its pictures drawn: the file embedded as an image, not a blank where it stands.
        assert.ok(imageSizes(pdf).includes('900×420'), `images: ${imageSizes(pdf)}`);
      });
    }
  } finally {
    outOfVault(REUSED_IMAGE);
  }
});

await story('a link alone on its line links that line, not the same word in a sentence', () =>
  inTitledNote('Export standalone link story', async () => {
    pasted(
      [
        'Read the docs here.',
        '',
        '[docs](https://example.org/docs)',
        '',
        'A wrapped [label that runs on long enough to wrap onto the next printed line of the ' +
          'page for certain, it is long](https://wrap.example.org) end.',
      ].join('\n'),
    );
    await untilIdle();
    const pdf = exported('standalone-link');
    // Only the second "docs", and the wrapped label on each of its two lines.
    const links = [
      '1 https://example.org/docs [docs]',
      '1 https://wrap.example.org A wrapped [label that runs on long enough to wrap onto the next printed line of the]',
      '1 https://wrap.example.org [page for certain, it is long] end.',
    ];
    assert.deepEqual(linkedTexts(pdf, links), links);
  }),
);

await story('exports straight after a paste, before the note is saved', () =>
  inTitledNote('Export straight after paste story', async () => {
    const lines = Array.from({ length: 40 }, (_, index) => `Pasted line ${index + 1}.`);
    pasted(lines.join('\n\n'));
    // No wait for the save: the PDF prints what the editor shows.
    assert.ok(read('state').pending.unsaved.length > 0, 'the paste was already saved');
    const pdf = exported('straight-after-paste');
    const text = allText(pdf);
    assert.match(text, /Pasted line 1\./);
    assert.match(text, /Pasted line 40\./);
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
      /REFUSED 409 ExportNoteToPdf: a file with that name is already there/,
    );
    assert.equal(execFileSync('cat', [path], { encoding: 'utf8' }), 'not a pdf');
  }),
);

rmSync(OUT, { recursive: true, force: true });
finish('PDF export stories');
