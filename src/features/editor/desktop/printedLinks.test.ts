// @vitest-environment jsdom
import { beforeAll, expect, it } from 'vitest';
import { Engine } from './engine';
import { drawLine } from './lineElements';
import { anchorsForPrint } from './lineSegments';
import { LineModel } from './lineModel';
import { printedLinks } from './printedLinks';
import { loadEngineBuild } from './__test__/loadEngineBuild';

beforeAll(loadEngineBuild);

/** `source` drawn as the desktop editor draws its lines. */
async function drawn(source: string): Promise<HTMLElement> {
  const engine = await Engine.restore({ token: 1, source, revision: 0, paused: false });
  const { lines } = LineModel.from(engine.projectAll());
  engine.free();
  const editor = document.createElement('div');
  editor.className = 'desktop-editor';
  for (const line of lines) {
    const element = document.createElement('div');
    drawLine(element, line);
    editor.append(element);
  }
  const wrap = document.createElement('div');
  wrap.append(editor);
  // As an export readies the page: only then do anchors carry their addresses.
  anchorsForPrint(wrap);
  return wrap;
}

it('lists the web links the note prints, in order, with the text printed beside each', async () => {
  const page = await drawn(
    [
      '---',
      'source: https://front.example',
      '---',
      'See [docs](https://a.test/1), then [docs](https://a.test/2).',
      'Bare https://b.test/x here, [note](other.md), [[welcome]].',
      'Mixed [**bo**ld](https://c.test) and foo[bar](https://d.test)baz.',
      '- item [e](https://e.test)',
      'A line that runs on for a good while before [far](https://f.test) it ends.',
    ].join('\n'),
  );
  expect(printedLinks(page)).toEqual([
    { text: 'docs', url: 'https://a.test/1', before: '\nSee ', after: ', then docs.\n' },
    { text: 'docs', url: 'https://a.test/2', before: '\nSee docs, then ', after: '.\n' },
    // Cut at the wikilink, which prints its label rather than its text.
    {
      text: 'https://b.test/x',
      url: 'https://b.test/x',
      before: '\nBare ',
      after: ' here, note, ',
    },
    // One link, though drawn as an anchor per format.
    { text: 'bold', url: 'https://c.test', before: '\nMixed ', after: ' and foobarbaz.\n' },
    { text: 'bar', url: 'https://d.test', before: '\nMixed bold and foo', after: 'baz.\n' },
    // Cut at the list marker.
    { text: 'e', url: 'https://e.test', before: 'item ', after: '\n' },
    // At most 32 characters, with no line start where it was cut.
    {
      text: 'far',
      url: 'https://f.test',
      before: 'runs on for a good while before ',
      after: ' it ends.\n',
    },
  ]);
});

it("ends a table cell's context in whitespace, not a line break: the next cell prints beside it", async () => {
  const page = await drawn(
    ['| name | site |', '| --- | --- |', '| home | [docs](https://g.test) |'].join('\n'),
  );
  const [link] = printedLinks(page);
  expect(link).toMatchObject({ text: 'docs', url: 'https://g.test' });
  expect(link?.before).toMatch(/^\s+$/);
  expect(link?.after).toMatch(/^\s+$/);
  expect(link?.before).not.toContain('\n');
  expect(link?.after).not.toContain('\n');
});
