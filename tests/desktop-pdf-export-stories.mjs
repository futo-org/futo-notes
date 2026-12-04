// Export to PDF on desktop (docs/spec/list/export-pdf.md): the open note as the editor draws
// it, printed by the window's own engine to a paginated PDF. Driven through `ExportNoteToPdf`,
// the note menu's item with `path` standing in for the save dialog, and read back with
// poppler's `pdfinfo`, `pdftotext` and `pdfimages`. Run against this worktree's `just tauri-dev`.
// `node tests/desktop-pdf-export-stories.mjs [filter]` runs the stories whose name holds it.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  act,
  finish,
  NOTE_END_KEY,
  onRow,
  pasted,
  read,
  story,
  until,
  untilIdle,
} from './lib/desktop-editor-story.mjs';
import {
  allText,
  exported,
  IMAGE_HEIGHT,
  IMAGE_WIDTH,
  imageSizes,
  info,
  inTitledNote,
  inVault,
  KEEPS_IMAGE,
  linkedTexts,
  linkUrls,
  OUT,
  outOfVault,
  pageLines,
  picturesAndTables,
  poppler,
  removeExports,
  REUSED_IMAGE,
  RUN,
  shownLines,
  solidPng,
  VAULT_IMAGE,
} from './lib/pdf-export-story.mjs';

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
      const covered = linkedTexts(pdf);
      if (covered) assert.deepEqual(covered, links);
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

await story(
  'a wide table whose first row wraps more on paper never ends a page on its header',
  () =>
    inTitledNote('Export wide table keeps story', async () => {
      // Twenty columns: on screen each is its 5em minimum, the table scrolled sideways; on paper
      // they share the page's width, far narrower, and the first row's words wrap onto several
      // times the rows. Measured as the screen's row scaled by the widths, the room kept under
      // the header fell far short, and pages 2 to 15 ended on it (before printKeeps measured at
      // paper width).
      const letters = 'abcdefghijklmnopqrs'.split('');
      const table = (n) =>
        [
          `| T${n} | ${letters.join(' | ')} |`,
          `|${' --- |'.repeat(20)}`,
          `| ${Array.from({ length: 20 }, () => 'lorem ipsum dolor sit amet').join(' | ')} |`,
          `| ${Array.from({ length: 20 }, () => 'z').join(' | ')} |`,
        ].join('\n');
      const sections = Array.from({ length: 16 }, (_, index) =>
        [
          Array.from({ length: index + 1 }, (_, line) => `Filler ${index + 1}.${line + 1}.`).join(
            '\n',
          ),
          table(index + 1),
        ].join('\n\n'),
      );
      pasted(sections.join('\n\n'));
      await untilIdle();
      const pdf = exported('wide-table-keeps');
      const pages = Number(info(pdf).Pages);
      assert.ok(pages > 3, `${pages} page(s)`);
      for (let page = 1; page < pages; page++) {
        // The header's first cell wraps on paper ("T" over "3"): either of its rows may end it.
        const [before, last] = shownLines(pdf, page).slice(-2);
        assert.ok(last, `page ${page} shows nothing`);
        // A row's words come in the PDF's order, not left to right.
        const header = (row) => ['a', 'b', 's'].every((cell) => row?.split(' ').includes(cell));
        const onHeader = header(last) || (/^\d+$/.test(last) && header(before));
        assert.ok(!onHeader, `page ${page} ends on its header: "${before}" / "${last}"`);
      }
    }),
);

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
    // Read off the annotations themselves, on every OS (the rectangles below may go unread):
    // "docs" linked once, the wrapped link on one or more rectangles.
    const urls = linkUrls(pdf);
    assert.deepEqual(
      urls.filter((url) => url.endsWith('/docs')),
      ['1 https://example.org/docs'],
    );
    assert.ok(urls.includes('1 https://wrap.example.org'), `links: ${urls}`);
    // Only the second "docs", and the wrapped label on each of its two lines.
    const links = [
      '1 https://example.org/docs [docs]',
      '1 https://wrap.example.org A wrapped [label that runs on long enough to wrap onto the next printed line of the]',
      '1 https://wrap.example.org [page for certain, it is long] end.',
    ];
    const covered = linkedTexts(pdf);
    if (covered && process.platform === 'darwin') {
      // WebKit writes one rectangle over every line a wrapped link touches (the spec's Gap):
      // only the standalone link's placement holds there.
      assert.deepEqual(
        covered.filter((link) => link.includes('/docs')),
        [links[0]],
      );
    } else if (covered) {
      assert.deepEqual(covered, links);
    }
  }),
);

await story('exports straight after a paste, in the same batch', () =>
  inTitledNote('Export straight after paste story', async () => {
    const lines = Array.from({ length: 40 }, (_, index) => `Pasted line ${index + 1}.`);
    // The paste and the export in one batch, nothing read between them. Puppet's receipt waits
    // for the page to settle, which outlasts the host's 500 ms save, so whether the export
    // found the paste saved yet is not asserted: the PDF prints what the editor shows.
    act('clipboard', { text: lines.join('\n\n') });
    const pdf = exported('straight-after-paste', [['Paste', {}]]);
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

// The title field keeps its screen height (at most 120px, the rest clipped): on paper the
// title prints whole, however many lines it wraps onto there.
await story('a long title prints whole, wrapping on the page', () => {
  const words = Array.from({ length: 25 }, (_, index) => `word${index + 1}`);
  return inTitledNote(`Long title ${RUN} ${words.join(' ')}`, async () => {
    const lines = pageLines(exported('long-title'), 1);
    for (const word of words) assert.match(lines.join(' '), new RegExp(`\\b${word}\\b`), word);
    // More lines than the field's 120px hold, so a clipped field would have lost some.
    const last = lines.findIndex((line) => /\bword25\b/.test(line));
    assert.ok(last >= 3, `the title wraps onto ${last + 1} line(s): ${lines.join(' | ')}`);
  });
});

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

removeExports();
finish('PDF export stories');
