// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import type { NotePreview } from '$shared/types/note';
import { editorHasUnseenChanges, hasDuplicateNoteTitle } from './noteSessionChanges';

const folds = vi.hoisted(() => ({ count: 0 }));
vi.mock('$lib/rules', async (importOriginal) => {
  const real = await importOriginal<typeof import('$lib/rules')>();
  return {
    ...real,
    collisionKey: (name: string) => {
      folds.count++;
      return real.collisionKey(name);
    },
  };
});

describe('hasDuplicateNoteTitle', () => {
  it('folds each note id once, so a keystroke in a large vault folds only the typed title', () => {
    const notes = Array.from({ length: 150_000 }, (_, i) => ({ id: `n${i}` }) as NotePreview);
    hasDuplicateNoteTitle('first', notes, null, null);
    folds.count = 0;

    expect(hasDuplicateNoteTitle('second', notes, null, null)).toBe(false);
    expect(folds.count).toBe(1);
  });
});

describe('editorHasUnseenChanges', () => {
  it.each([
    [
      'reports typed content the save pipeline never saw',
      '# Fresh note',
      '',
      'Untitled',
      'Untitled',
      true,
    ],
    ['reports an unsaved title-only change', 'body', 'body', 'Renamed', 'Original', true],
    ['is clean when editor and title match the last save', 'body', 'body', 'Same', 'Same', false],
    [
      'is clean when there is no editor (content undefined)',
      undefined,
      'anything',
      'a',
      'b',
      false,
    ],
  ])('%s', (_name, editorContent, savedContent, title, savedTitle, expected) => {
    expect(editorHasUnseenChanges({ editorContent, savedContent, title, savedTitle })).toBe(
      expected,
    );
  });
});
