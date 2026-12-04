// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { anchorsForPrint } from './lineSegments';
import { mountView } from './__test__/mountView';

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

function mouse(type: string, target: EventTarget, fields: MouseEventInit = {}): void {
  target.dispatchEvent(
    new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, detail: 1, ...fields }),
  );
}

it('opens a wikilink and a link on release, moving no caret', async () => {
  const { view, engine, opened } = await mountView('go [[Projects/Roadmap]] and [docs](u) x', [
    'Projects/Roadmap',
  ]);
  view.selection.selectRange(0, 0);
  const wikilink = view.dom.querySelector('.wikilink')!;
  mouse('mousedown', wikilink, { metaKey: true });
  mouse('mouseup', document);
  const link = view.dom.querySelector('.link')!;
  mouse('mousedown', link);
  mouse('mouseup', document);
  mouse('mousedown', wikilink, { button: 1 });
  mouse('mouseup', document, { button: 1 });
  expect(opened.map(({ link, gesture }) => [link, gesture.button, gesture.metaKey])).toEqual([
    [{ kind: 'wikilink', noteId: 'Projects/Roadmap', target: 'Projects/Roadmap' }, 0, true],
    [{ kind: 'link', destination: 'u' }, 0, false],
    [{ kind: 'wikilink', noteId: 'Projects/Roadmap', target: 'Projects/Roadmap' }, 1, false],
  ]);
  expect(view.selection.range()).toEqual({ start: 0, end: 0 });
  view.destroy();
  engine.free();
});

it('opens nothing for a press that moves first, a Shift press or a double click', async () => {
  const { view, engine, opened } = await mountView('go [[Note]] x');
  const wikilink = view.dom.querySelector('.wikilink')!;
  mouse('mousedown', wikilink, { clientX: 10, clientY: 10 });
  mouse('mousemove', document, { clientX: 40, clientY: 10, buttons: 1 });
  mouse('mouseup', document);
  mouse('mousedown', wikilink, { shiftKey: true });
  mouse('mouseup', document);
  mouse('mousedown', wikilink, { detail: 2 });
  mouse('mouseup', document);
  expect(opened).toEqual([]);
  view.destroy();
  engine.free();
});

it('never lets the page follow a web address’s anchor, and shows its menu no address', async () => {
  vi.useFakeTimers();
  const { view, engine } = await mountView('see [docs](https://x.test) now');
  const anchor = view.dom.querySelector('a.link')!;
  // On screen it has no address at all; an export gives it one while it prints.
  expect(anchor.hasAttribute('href')).toBe(false);
  const restore = anchorsForPrint(view.dom);
  const prevented = (type: string, fields: MouseEventInit = {}, target: Element = anchor) => {
    const event = new MouseEvent(type, { bubbles: true, cancelable: true, ...fields });
    target.dispatchEvent(event);
    return event.defaultPrevented;
  };
  expect(prevented('click', {}, anchor.parentElement!)).toBe(false);
  expect([
    prevented('click'),
    prevented('click', { ctrlKey: true }),
    prevented('click', { metaKey: true }),
    prevented('click', { shiftKey: true }),
    prevented('auxclick', { button: 1 }),
  ]).toEqual([true, true, true, true, true]);
  // What the engine reads for its menu, right after the event: no address to open.
  let hrefForMenu: string | null = 'unread';
  const read = () => (hrefForMenu = anchor.getAttribute('href'));
  window.addEventListener('contextmenu', read);
  prevented('contextmenu', { button: 2 });
  window.removeEventListener('contextmenu', read);
  expect(hrefForMenu).toBeNull();
  vi.runAllTimers();
  expect(anchor.getAttribute('href')).toBe('https://x.test');
  restore();
  vi.useRealTimers();
  view.destroy();
  engine.free();
});

it('leaves no address on an anchor whose export ended while its menu was open', async () => {
  vi.useFakeTimers();
  const { view, engine } = await mountView('see [docs](https://x.test) now');
  const anchor = view.dom.querySelector('a.link')!;
  const restore = anchorsForPrint(view.dom);
  anchor.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, button: 2 }));
  restore();
  vi.runAllTimers();
  expect(anchor.hasAttribute('href')).toBe(false);
  vi.useRealTimers();
  view.destroy();
  engine.free();
});
