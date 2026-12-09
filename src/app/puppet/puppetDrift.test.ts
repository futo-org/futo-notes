// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { lineModelDrift } from '$features/editor/desktop/lineDrift';
import { LineModel } from '$features/editor/desktop/lineModel';
import { mountView } from '$features/editor/desktop/__test__/mountView';
import { AROUND, BOUNDED_CHECK, WHOLE_NOTE_BYTES, drawnDrift, engineLines } from './puppetDrift';
import { puppetProviders } from './puppetRegistry';
import { textEditorDoc } from './puppetTextEditorReads';

/** Pictures load as they near the pane (pictureLoading.ts): in jsdom, none does. */
function stubPictureLoading(): void {
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  puppetProviders.textEditor = null;
  document.body.replaceChildren();
});

const BLOCKS = [
  '---',
  'title: front',
  '---',
  '# Head with **bold** and #tag',
  'text with [[a note]] and [link](https://x.test) 🙂',
  '',
  '- one',
  '  - two *it*',
  '1. three',
  '- [ ] task',
  '> quote',
  '> > deeper',
  '```js',
  'const a = 1;',
  '',
  'const b = 2;',
  '```',
  '```',
  'right under',
  '```',
  '| a | b |',
  '| :- | -: |',
  '| 1 | 2 |',
  '',
  '***',
  '![](pic.png)',
  'crlf line\r',
  'after crlf',
  '',
].join('\n');

it('reads any stretch of lines as the whole note reads them, its first and last included', async () => {
  stubPictureLoading();
  const { view, engine } = await mountView(BLOCKS, ['a note']);
  const lines = view.displayLines();
  const whole = LineModel.from(engine.projectAll()).lines;
  expect(lineModelDrift(lines, whole)).toBeNull();
  for (let from = 0; from < lines.length; from++) {
    for (let to = from + 1; to <= Math.min(from + 4, lines.length); to++) {
      const read = engineLines(view, engine, lines, from, to);
      expect([from, to, lineModelDrift(lines.slice(from, to), read, from)]).toEqual([
        from,
        to,
        null,
      ]);
    }
  }
});

it('checks a note past the whole-note size around the selection and its length, and says so', async () => {
  const line = 'a line of plain words, long enough to make a large note';
  const count = Math.ceil(WHOLE_NOTE_BYTES / line.length) + 100;
  const { view } = await mountView(Array.from({ length: count }, () => line).join('\n'));
  expect(drawnDrift(view)).toEqual({ drift: null, bounded: BOUNDED_CHECK });
  const lines = view.displayLines() as { heading: number; text: string }[];
  // The caret is at the start: a line AROUND below it is past the check, one inside it is not.
  lines[AROUND + 5].heading = 2;
  expect(drawnDrift(view).drift).toBeNull();
  lines[AROUND - 5].heading = 2;
  expect(drawnDrift(view).drift).toMatch(new RegExp(`^line ${AROUND - 4}: the page has`));
  lines[AROUND - 5].heading = 0;
  // Text the page lost, off the lines checked, shows in the note's length.
  lines[count - 1].text = 'shorter';
  expect(drawnDrift(view).drift).toMatch(/^the page's lines hold \d+ display bytes, the engine's/);
});

it("says what it checked on a large note's one-line doc as on the whole doc", async () => {
  const line = 'a line of plain words, long enough to make a large note';
  const count = Math.ceil(WHOLE_NOTE_BYTES / line.length) + 100;
  const { view } = await mountView(Array.from({ length: count }, () => line).join('\n'));
  // jsdom lays nothing out: each line paints 20 px under the last, the pane shows 400 px.
  const elements = view.lineElements();
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const index = elements.indexOf(this as HTMLElement);
    const top = index < 0 ? 0 : index * 20;
    return DOMRect.fromRect({ x: 0, y: top, width: 300, height: index < 0 ? 400 : 20 });
  });
  puppetProviders.textEditor = {
    view: () => view,
    note: () => 'big',
    source: () => null,
    idle: () => true,
  };
  const checked = (args: { line?: number }) => {
    const { status, body } = textEditorDoc(args);
    return [status, (body as { checked?: string }).checked];
  };
  expect(checked({})).toEqual([200, BOUNDED_CHECK]);
  expect(checked({ line: 1 })).toEqual([200, BOUNDED_CHECK]);
});
