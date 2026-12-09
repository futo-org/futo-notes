// @vitest-environment jsdom
import { beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { Engine } from './engine';
import { drawLine } from './lineElements';
import { LineModel } from './lineModel';
import { anchorsForPrint, segmentsOf } from './lineSegments';
import { loadEngineBuild } from './__test__/loadEngineBuild';

/** Every ask of the engine for the address a link opens outside the app. */
const classified = vi.hoisted(() => vi.fn());
vi.mock('./engine', async (original) => {
  const engine = await original<typeof import('./engine')>();
  return {
    ...engine,
    externalLinkUrl: (destination: string) => {
      classified(destination);
      return engine.externalLinkUrl(destination);
    },
  };
});

beforeAll(loadEngineBuild);
beforeEach(() => classified.mockClear());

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

it('draws each link as an anchor holding its destination, with no address to follow', async () => {
  const [line] = await linesOf(
    'a [web](https://x.test/p?q=1) [**bo**ld](mailto:a@b.c) [note](other.md) [[x]] [js](javascript:alert(1))',
  );
  const element = document.createElement('div');
  drawLine(element, line);
  const drawn = () =>
    [...element.children].map((child) => [
      child.localName,
      child.className,
      child.textContent,
      child.getAttribute('href'),
    ]);
  expect(drawn()).toEqual([
    ['a', 'link', 'web', null],
    ['a', 'bold link', 'bo', null],
    ['a', 'link', 'ld', null],
    ['a', 'link', 'note', null],
    ['span', 'atom wikilink unresolved', '[[x]]', null],
    ['a', 'link', 'js', null],
  ]);
  // Drawing asked the engine for no link's address: that costs a call into WASM per link.
  expect(classified).toHaveBeenCalledTimes(0);

  // For a print, a link that opens outside the app gets its address as written, then loses it.
  const restore = anchorsForPrint(element);
  expect(drawn().map(([, , text, href]) => [text, href])).toEqual([
    ['web', 'https://x.test/p?q=1'],
    ['bo', 'mailto:a@b.c'],
    ['ld', 'mailto:a@b.c'],
    ['note', null],
    ['[[x]]', null],
    ['js', null],
  ]);
  // A press is a click on the text, never a link's drag; and no anchor is a focus target of
  // its own, which a right click on it would move the note's focus to.
  const anchor = element.querySelector('a')!;
  expect([anchor.draggable, anchor.hasAttribute('tabindex')]).toEqual([false, false]);
  restore();
  expect(drawn().every(([, , , href]) => href === null)).toBe(true);
  expect(anchor.hasAttribute('draggable')).toBe(false);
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
  anchorsForPrint(element);
  expect((element.firstChild as Element).getAttribute('href')).toBe('https://y.test');
});
