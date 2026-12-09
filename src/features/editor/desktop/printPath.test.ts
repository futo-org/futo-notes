// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, expect, it } from 'vitest';
import { markPrintPath, PRINT_PATH } from './printPath';

afterEach(() => document.body.replaceChildren());

/** The two rules in print.css that hide what is off the path to the printed note: their
 *  selectors, `:has()`'s first. */
function hidingSelectors(): string[] {
  const css = readFileSync(resolve(import.meta.dirname, '../../../styles/print.css'), 'utf8');
  const selectors = [...css.matchAll(/^\s*(body[^{]*)\{\s*display: none !important;/gm)].map(
    ([, selector]) => selector.replace(/\s+/g, ' ').replace(/\( /g, '(').replace(/ \)/g, ')'),
  );
  expect(selectors).toHaveLength(2);
  return selectors;
}

/** A window as the shell lays it out: the top band, the sidebar, a tab strip, a note held
 *  hidden in a background tab and the open one, whose editor is printing. */
function shell(): HTMLElement {
  document.body.innerHTML = `
    <div id="app"><div class="notes-shell desktop-layout">
      <header class="band"><button>Menu</button></header>
      <aside class="sidebar"><div class="row">another note</div></aside>
      <div class="desktop-body">
        <div class="tabs"><span>tab</span></div>
        <main class="note-main">
          <div class="note-body is-hidden"><div class="title">hidden</div></div>
          <div class="note-body"><div class="title">open</div>
            <div class="desktop-editor-wrap"><div class="desktop-editor">text</div></div>
          </div>
        </main>
      </div>
      <div class="toast">Saved</div>
    </div></div>`;
  return document.querySelector('.desktop-editor-wrap')!;
}

const names = (elements: Iterable<Element>) =>
  [...elements].map((element) => element.id || element.className || element.localName);

it('marks the path from the page to the printed note, and only for as long as it prints', () => {
  const editor = shell();
  const restore = markPrintPath(editor);
  expect(names(document.querySelectorAll(`[${PRINT_PATH}]`))).toEqual([
    'body',
    'app',
    'notes-shell desktop-layout',
    'desktop-body',
    'note-main',
  ]);
  restore();
  expect(document.querySelectorAll(`[${PRINT_PATH}]`)).toHaveLength(0);
});

it('hides off paper what the `:has()` rule hides, with no `:has()` at all', () => {
  const [withHas, fallback] = hidingSelectors();
  expect(fallback).not.toContain(':has(');
  const editor = shell();
  // Unmarked, the fallback hides nothing: an engine with `:has()` prints by the first rule.
  expect(document.querySelectorAll(fallback)).toHaveLength(0);
  const restore = markPrintPath(editor);
  const hidden = names(document.querySelectorAll(fallback));
  expect(hidden).toEqual([
    'band',
    'button',
    'sidebar',
    'row',
    'tabs',
    'span',
    'note-body is-hidden',
    'title',
    'toast',
  ]);
  expect(names(document.querySelectorAll(withHas))).toEqual(hidden);
  restore();
});
