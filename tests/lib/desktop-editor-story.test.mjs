// The stories' vault guard, in a temp HOME and data folder: never the real vault.
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { devVault } from './desktop-editor-story.mjs';

let root;
let home;
let dataDir;
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'futo-story-vault-'));
  home = join(root, 'home');
  dataDir = join(root, 'checkout', '.tauri-data');
  mkdirSync(join(home, 'Documents', 'futo-notes'), { recursive: true });
  mkdirSync(join(dataDir, 'notes'), { recursive: true });
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

/** The dev app's notes folder as tauri-dev.mjs records it. */
function runsOn(notesDir) {
  writeFileSync(join(dataDir, 'notes-dir-override.json'), JSON.stringify({ notesDir }));
}

it("takes the checkout's own throwaway vault", () => {
  runsOn(join(dataDir, 'notes'));
  expect(devVault({ dataDir, home })).toBe(join(dataDir, 'notes'));
});

it('refuses the release vault however the path reaches it', () => {
  const fake = join(home, 'Documents', 'fake-notes');
  symlinkSync(join(home, 'Documents', 'futo-notes'), fake);
  runsOn(fake);
  expect(() => devVault({ dataDir, home })).toThrow(/is the release vault/);
  runsOn(join(fake, 'sub'));
  expect(() => devVault({ dataDir, home })).toThrow(/is inside the release vault/);
  runsOn(join(home, 'Documents'));
  expect(() => devVault({ dataDir, home })).toThrow(/holds the release vault/);
});
