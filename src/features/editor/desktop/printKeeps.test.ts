// @vitest-environment jsdom
import { afterEach, beforeAll, expect, it, vi } from 'vitest';
import { Engine } from './engine';
import { drawLine } from './lineElements';
import { LineModel } from './lineModel';
import { keepForPrint, PAPER_COLUMN, PRINT_KEEP, PRINT_MEASURE } from './printKeeps';
import { loadEngineBuild } from './__test__/loadEngineBuild';

beforeAll(loadEngineBuild);
afterEach(() => vi.restoreAllMocks());

async function drawn(source: string) {
  const engine = await Engine.restore({ token: 1, source, revision: 0, paused: false });
  const { lines } = LineModel.from(engine.projectAll());
  engine.free();
  const elements = lines.map((line) => {
    const element = document.createElement('div');
    drawLine(element, line);
    return element;
  });
  return { lines, elements };
}

/** Lay `elements` out as a column of rows `heights` tall, `width` wide. */
function laidOut(elements: HTMLElement[], heights: number[], width = 760) {
  const tops = heights.map((_, index) => heights.slice(0, index).reduce((a, b) => a + b, 0));
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
    this: HTMLElement,
  ) {
    const line = elements.findIndex((element) => element === this || element.contains(this));
    const top = tops[line] ?? 0;
    const height = heights[line] ?? 0;
    return DOMRect.fromRect({ x: 0, y: top, width, height });
  });
}

it('keeps a heading with the picture under it, whole', async () => {
  const { lines, elements } = await drawn('# Picture\n\n![p](a.png)\n\ntext');
  expect(lines.map((line) => line.text === '')).toEqual([false, true, false, true, false]);
  // Heading 40, blank 24, picture line 300 (as laid out at the paper's width).
  laidOut(elements, [40, 24, 300, 24, 24]);
  const restore = keepForPrint(lines, elements);
  expect(elements.map((element) => element.style.getPropertyValue(PRINT_KEEP))).toEqual([
    '324px',
    '',
    '',
    '',
    '',
  ]);
  restore();
  expect(elements[0].style.getPropertyValue(PRINT_KEEP)).toBe('');
});

it('keeps a table header with its first body row', async () => {
  const { lines, elements } = await drawn('words\n\n| a | b |\n| - | - |\n| c | d |');
  const header = lines.findIndex((line) => line.table?.role === 'header');
  laidOut(
    elements,
    lines.map((line) => (line.table?.role === 'delimiter' ? 0 : 24)),
  );
  const restore = keepForPrint(lines, elements);
  const kept = elements.map((element) => element.style.getPropertyValue(PRINT_KEEP));
  expect(kept.filter((value) => value !== '')).toHaveLength(1);
  // Its row's 24px and a line for a wrap.
  expect(kept[header]).toBe('48px');
  restore();
  expect(elements[header].style.getPropertyValue(PRINT_KEEP)).toBe('');
});

it('keeps a heading through every blank line under it to the first row of the text after', async () => {
  // Six blank lines: more than the four lines the print CSS keeps under any heading.
  const { lines, elements } = await drawn('# Text\n\n\n\n\n\n\nwords that may wrap\nmore');
  const heights = [40, 24, 24, 24, 24, 24, 24, 48, 24];
  laidOut(elements, heights);
  vi.spyOn(window, 'getComputedStyle').mockReturnValue({
    lineHeight: '24px',
  } as CSSStyleDeclaration);
  const restore = keepForPrint(lines, elements);
  const kept = elements.map((element) => element.style.getPropertyValue(PRINT_KEEP));
  // The six blank lines, then the paragraph's first row only: a wrapped paragraph may break.
  expect(kept).toEqual([`${6 * 24 + 24}px`, '', '', '', '', '', '', '', '']);
  restore();
  expect(elements[0].style.getPropertyValue(PRINT_KEEP)).toBe('');
});

it('keeps a heading through blank lines to a whole code line, which never breaks', async () => {
  const { lines, elements } = await drawn('## Code\n\n\n\n\n\n```js\nlet a = 1;\n```');
  const code = lines.findIndex((line) => line.code !== null);
  const heights = lines.map((_, index) => (index === 0 ? 40 : index === code ? 51 : 24));
  laidOut(elements, heights);
  const restore = keepForPrint(lines, elements);
  expect(elements[0].style.getPropertyValue(PRINT_KEEP)).toBe(`${(code - 1) * 24 + 51}px`);
  restore();
});

it("measures a table's first row as the paper's column lays it out, not the screen's", async () => {
  const { lines, elements } = await drawn('| a | b |\n| - | - |\n| long words | c |');
  const editor = document.createElement('div');
  editor.className = 'desktop-editor';
  editor.append(...elements);
  // Its first row is one line on screen and wraps onto four at the paper's width.
  let widthMeasured = '';
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
    this: HTMLElement,
  ) {
    const paper = editor.classList.contains(PRINT_MEASURE);
    if (paper) widthMeasured = editor.style.width;
    const index = elements.indexOf(this);
    const heights = [24, 0, paper ? 96 : 24];
    const top = heights.slice(0, index).reduce((a, b) => a + b, 0);
    return DOMRect.fromRect({ x: 0, y: top, width: 700, height: heights[index] ?? 0 });
  });
  const restore = keepForPrint(lines, elements);
  expect(widthMeasured).toBe(`${PAPER_COLUMN}px`);
  expect(editor.classList.contains(PRINT_MEASURE)).toBe(false);
  expect(editor.style.width).toBe('');
  expect(elements[0].style.getPropertyValue(PRINT_KEEP)).toBe(`${96 + 24}px`);
  restore();
});

it('keeps a heading with a table under it as far as the table keeps its header', async () => {
  const { lines, elements } = await drawn('## Table\n\n| a | b |\n| - | - |\n| c | d |');
  const header = lines.findIndex((line) => line.table?.role === 'header');
  // Heading 40, blank 24, header 24, delimiter 0, first row 72.
  laidOut(elements, [40, 24, 24, 0, 72]);
  vi.spyOn(window, 'getComputedStyle').mockReturnValue({
    lineHeight: '24px',
  } as CSSStyleDeclaration);
  const restore = keepForPrint(lines, elements);
  // The blank line and the header row, then the header's own keep: its row and a line more.
  expect(elements[0].style.getPropertyValue(PRINT_KEEP)).toBe(`${24 + 24 + 72 + 24}px`);
  expect(elements[header].style.getPropertyValue(PRINT_KEEP)).toBe(`${72 + 24}px`);
  restore();
});
