// @vitest-environment jsdom
import { beforeAll, expect, it } from 'vitest';
import { Engine } from './engine';
import { drawnLineDrift } from './lineDrift';
import { drawLine } from './lineElements';
import { LineModel } from './lineModel';
import { anchorsForPrint } from './lineSegments';
import { PRINT_KEEP } from './printKeeps';
import { loadEngineBuild } from './__test__/loadEngineBuild';

beforeAll(loadEngineBuild);

it('reads a page made ready for an export as drawing its lines', async () => {
  const engine = await Engine.restore({
    token: 1,
    source: '# Head\n\nsee [docs](https://x.test) now',
    revision: 0,
    paused: false,
  });
  const { lines } = LineModel.from(engine.projectAll());
  engine.free();
  const elements = lines.map((line) => {
    const element = document.createElement('div');
    drawLine(element, line);
    return element;
  });
  const editor = document.createElement('div');
  editor.append(...elements);
  expect(drawnLineDrift(elements, lines)).toBeNull();
  // What an export puts on the page while it prints is the export's, not the lines'.
  const restore = anchorsForPrint(editor);
  elements[0].style.setProperty(PRINT_KEEP, '120px');
  expect(editor.querySelector('a')?.getAttribute('href')).toBe('https://x.test');
  expect(drawnLineDrift(elements, lines)).toBeNull();
  restore();
});
