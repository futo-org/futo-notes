// @vitest-environment jsdom
import { beforeAll, expect, it } from 'vitest';
import { Engine } from './engine';
import { drawLine } from './lineElements';
import { LineModel } from './lineModel';
import { segmentsOf } from './lineSegments';
import { loadEngineBuild } from './__test__/loadEngineBuild';

beforeAll(loadEngineBuild);

async function linesOf(source: string): Promise<LineModel['lines']> {
  const engine = await Engine.restore({ token: 1, source, revision: 0, paused: false });
  const { lines } = LineModel.from(engine.projectAll());
  engine.free();
  return lines;
}

it('draws a wikilink in the formats of the text around it, as a link label', async () => {
  const lines = await linesOf('**a [[x]] b**\n*a [[x]]*\n~~[[x]] b~~\n[[x]] **b**');
  const wikilinkClasses = lines.map((line) =>
    segmentsOf(line)
      .filter((segment) => segment.className.includes('wikilink'))
      .map((segment) => segment.className),
  );
  expect(wikilinkClasses).toEqual([
    ['atom wikilink unresolved bold'],
    ['atom wikilink unresolved italic'],
    ['atom wikilink unresolved strike'],
    ['atom wikilink unresolved'],
  ]);
});

it('draws a link that opens outside the app as an anchor to its address as written', async () => {
  const [line] = await linesOf(
    'a [web](https://x.test/p?q=1) [**bo**ld](mailto:a@b.c) [note](other.md) [[x]] [js](javascript:alert(1))',
  );
  const element = document.createElement('div');
  drawLine(element, line);
  const drawn = [...element.children].map((child) => [
    child.localName,
    child.className,
    child.textContent,
    child.getAttribute('href'),
  ]);
  expect(drawn).toEqual([
    ['a', 'link', 'web', 'https://x.test/p?q=1'],
    ['a', 'bold link', 'bo', 'mailto:a@b.c'],
    ['a', 'link', 'ld', 'mailto:a@b.c'],
    ['span', 'link', 'note', null],
    ['span', 'atom wikilink unresolved', '[[x]]', null],
    ['span', 'link', 'js', null],
  ]);
  // A press is a click on the text, never a link's drag, and Tab never stops on one.
  const anchor = element.querySelector('a')!;
  expect([anchor.draggable, anchor.tabIndex]).toEqual([false, -1]);
});

it('keeps a link’s anchor while its label is typed in, and draws it again for a new address', async () => {
  const [before, typed, moved] = await linesOf(
    '[web](https://x.test)\n\n[wXeb](https://x.test)\n\n[wXeb](https://y.test)',
  ).then((lines) => lines.filter((line) => line.text !== ''));
  const element = document.createElement('div');
  drawLine(element, before);
  const anchor = element.firstChild;
  drawLine(element, typed);
  expect(element.firstChild).toBe(anchor);
  expect(element.textContent).toBe('wXeb');
  drawLine(element, moved);
  expect(element.firstChild).not.toBe(anchor);
  expect((element.firstChild as Element).getAttribute('href')).toBe('https://y.test');
});
