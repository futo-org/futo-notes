// @vitest-environment jsdom
import { afterEach, expect, it } from 'vitest';
import { pictureOf } from './pictureElements';
import type { ImageUrls } from './pictureLoading';
import { mountImageNote, type ImageNote } from './__test__/mountImageNote';

let note: ImageNote | null = null;
afterEach(() => {
  note?.close();
  note = null;
});

type Listener = () => void;

/** A shell resolving vault files by request, as desktop's `getImageUrl` does. */
function vaultUrls(found = true): ImageUrls & { requested: string[]; land(name: string): void } {
  const known = new Map<string, string>();
  const listeners = new Set<Listener>();
  const requested: string[] = [];
  return {
    requested,
    resolve: (destination) =>
      /^(https?|data):/.test(destination) ? destination : (known.get(destination) ?? ''),
    request: (destination) => {
      requested.push(destination);
      return Promise.resolve(found);
    },
    onChange: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    land(name) {
      known.set(name, `asset://localhost/vault/${name}`);
      listeners.forEach((listener) => listener());
    },
  };
}

const drawn = (): Promise<void> => new Promise((resolve) => setTimeout(resolve));
const pictures = (note: ImageNote): HTMLImageElement[] =>
  [...note.view.dom.querySelectorAll('.atom.image')].map((image) => pictureOf(image)!);

it('resolves and loads a picture only once it comes near the pane', async () => {
  const urls = vaultUrls();
  note = await mountImageNote('![](a.png)\n![](https://example.com/b.png)', urls);
  await drawn();
  expect(urls.requested).toEqual([]);
  note.bringNear();
  const [vault, remote] = pictures(note);
  expect(urls.requested).toEqual(['a.png']);
  expect(vault.hasAttribute('src')).toBe(false);
  expect(remote.getAttribute('src')).toBe('https://example.com/b.png');
  urls.land('a.png');
  expect(vault.getAttribute('src')).toBe('asset://localhost/vault/a.png');
});

it('marks a picture that will not load, and clears the mark when it does', async () => {
  const urls = vaultUrls();
  urls.land('gone.png');
  note = await mountImageNote('![](gone.png)', urls);
  await drawn();
  note.bringNear();
  const [picture] = pictures(note);
  picture.dispatchEvent(new Event('error'));
  expect(picture.parentElement!.hasAttribute('data-missing')).toBe(true);
  picture.dispatchEvent(new Event('load'));
  expect(picture.parentElement!.hasAttribute('data-missing')).toBe(false);
});

it('never marks a picture missing by the answer for the image it showed before', async () => {
  // old.png's request answers "not found" once the picture shows new.png, whose is still out.
  const answers = new Map<string, (found: boolean) => void>();
  const urls: ImageUrls = {
    resolve: () => '',
    request: (destination) => new Promise((done) => answers.set(destination, done)),
    onChange: () => () => {},
  };
  note = await mountImageNote('![](old.png)', urls);
  await drawn();
  note.bringNear();
  const [picture] = pictures(note);
  picture.setAttribute('data-source', 'new.png');
  await drawn();
  expect([...answers.keys()]).toEqual(['old.png', 'new.png']);
  answers.get('old.png')!(false);
  await drawn();
  expect(picture.parentElement!.hasAttribute('data-missing')).toBe(false);
  answers.get('new.png')!(false);
  await drawn();
  expect(picture.parentElement!.hasAttribute('data-missing')).toBe(true);
});

it('marks a picture whose file the shell cannot find', async () => {
  const urls = vaultUrls(false);
  note = await mountImageNote('![](not-synced-yet.png)', urls);
  await drawn();
  note.bringNear();
  await drawn();
  const [picture] = pictures(note);
  expect(picture.parentElement!.hasAttribute('data-missing')).toBe(true);
  urls.land('not-synced-yet.png');
  expect(picture.getAttribute('src')).toBe('asset://localhost/vault/not-synced-yet.png');
});

it('loads every picture for a print only once each one has handled its load', async () => {
  const urls = vaultUrls();
  urls.land('a.png');
  note = await mountImageNote('![](a.png)', urls);
  await drawn();
  const [picture] = pictures(note);
  // A picture its engine already holds is complete the moment it is given its URL, and its
  // load event comes a moment later: printed before it, that event changes the page mid-print.
  Object.defineProperty(picture, 'complete', { get: () => picture.hasAttribute('src') });
  let ready = false;
  const loading = note.view.pictures.loadAll(2_000).then(() => (ready = true));
  expect(picture.getAttribute('src')).toBe('asset://localhost/vault/a.png');
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(ready).toBe(false);
  picture.dispatchEvent(new Event('load'));
  await loading;
});

it('prints a picture still loading at the deadline as its label, on paper only, until the export ends', async () => {
  const urls = vaultUrls();
  urls.land('slow.png');
  note = await mountImageNote('![](slow.png)', urls);
  await drawn();
  const [picture] = pictures(note);
  const restore = await note.view.pictures.loadAll(100);
  const atom = picture.parentElement!;
  expect(atom.hasAttribute('data-print-missing')).toBe(true);
  // The screen keeps waiting for it: only the print shows the label.
  expect(atom.hasAttribute('data-missing')).toBe(false);
  restore();
  expect(atom.hasAttribute('data-print-missing')).toBe(false);
});

it('counts a picture given a new address as loading, though it was missing before', async () => {
  const urls = vaultUrls(false);
  note = await mountImageNote('![](late.png)', urls);
  await drawn();
  note.bringNear();
  await drawn();
  const [picture] = pictures(note);
  expect(picture.parentElement!.hasAttribute('data-missing')).toBe(true);
  // Its file syncs in: it is given its URL, the mark from before still on it until it loads.
  urls.land('late.png');
  expect(picture.getAttribute('src')).toBe('asset://localhost/vault/late.png');
  Object.defineProperty(picture, 'complete', { get: () => false });
  let ready = false;
  const loading = note.view.pictures.loadAll(2_000).then((restore) => {
    ready = true;
    return restore;
  });
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(ready).toBe(false);
  picture.dispatchEvent(new Event('load'));
  (await loading)();
  expect(picture.parentElement!.hasAttribute('data-print-missing')).toBe(false);
});

it('watches a picture drawn by an edit, and forgets one deleted', async () => {
  const urls = vaultUrls();
  note = await mountImageNote('x', urls);
  note.view.selection.selectRange(1, 1);
  note.view.insert('![](c.png)');
  await drawn();
  note.bringNear();
  expect(urls.requested).toEqual(['c.png']);
  note.view.run((engine) => engine.undo());
  await drawn();
  urls.requested.length = 0;
  note.bringNear();
  expect(urls.requested).toEqual([]);
});
