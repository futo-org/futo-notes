import { describe, it, expect, beforeEach, afterAll, vi } from 'vitest';
import { deleteImage, getImageWebPath, listImageFiles } from './imageFiles';
import {
  clearVaultImageUrlCache,
  requestVaultImageUrl,
  resolveVaultImageSrc,
} from './vaultImageSrc';
import {
  installVaultImageUrlResolver,
  uninstallVaultImageUrlResolver,
} from './vaultImageUrlResolver';

vi.mock('$lib/platform');

import { testFS } from '$lib/platform';
import fs from 'node:fs';
import path from 'node:path';

beforeEach(() => {
  testFS._reset();
});

afterAll(() => {
  testFS._cleanup();
});

describe('listImageFiles', () => {
  it('lists only image files, newest first', async () => {
    await testFS.writeNote('some-note', '# A note');
    const older = path.join(testFS.root, 'older.png');
    const newer = path.join(testFS.root, 'newer.jpg');
    fs.writeFileSync(older, 'data-1');
    fs.writeFileSync(newer, 'data-22');
    fs.utimesSync(older, 1000, 1000);
    fs.utimesSync(newer, 2000, 2000);

    expect(await listImageFiles()).toEqual([
      { filename: 'newer.jpg', size: 7, mtime: 2_000_000 },
      { filename: 'older.png', size: 6, mtime: 1_000_000 },
    ]);
  });
});

describe('deleteImage', () => {
  it('deletes an image that lives in a folder', async () => {
    fs.mkdirSync(path.join(testFS.root, 'trip'));
    fs.writeFileSync(path.join(testFS.root, 'trip', 'beach.png'), 'image-data');

    await deleteImage('trip/beach.png');

    expect(await listImageFiles()).toEqual([]);
  });

  it('rejects non-image extensions', async () => {
    await expect(deleteImage('note.md')).rejects.toThrow('not an image filename');
    await expect(deleteImage('file.txt')).rejects.toThrow('not an image filename');
  });
});

/* The Images view names a file as it is on disk; a note names it in Markdown, which Rust
 * decodes (GH #65). The two reach the platform through different doors. */
describe('vault image URLs', () => {
  it('the Images view loads a file by its own name, the editor by its reference', async () => {
    fs.mkdirSync(path.join(testFS.root, 'trip'));
    fs.writeFileSync(path.join(testFS.root, 'trip', 'beach.png'), 'image-data');
    fs.writeFileSync(path.join(testFS.root, 'my%20photo.png'), 'image-data');
    clearVaultImageUrlCache();
    installVaultImageUrlResolver();
    try {
      expect(await getImageWebPath('my%20photo.png')).toBe(
        path.join(testFS.root, 'my%20photo.png'),
      );
      expect(await requestVaultImageUrl('trip/beach.png')).toBe(true);
      expect(resolveVaultImageSrc('trip/beach.png')).toBe(
        path.join(testFS.root, 'trip', 'beach.png'),
      );
      // Decoding is Rust's; the test double refuses rather than guess.
      expect(await requestVaultImageUrl('my%20photo.png')).toBe(false);
    } finally {
      uninstallVaultImageUrlResolver();
      clearVaultImageUrlCache();
    }
  });
});
