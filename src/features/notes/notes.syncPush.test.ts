import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({ notifySaved: vi.fn() }));

vi.mock('$features/sync/autoSync', () => ({
  notifySaved: mocks.notifySaved,
  pauseSync: vi.fn(),
  resumeSync: vi.fn(),
  waitForSyncIdle: vi.fn(),
}));

import { createNote, deleteNote, moveNote, refreshNotesAfterSync } from './notes.svelte';
import { _setLocalNoteStoreForTest } from '$lib/localNoteStore';
import { fakeStore, mutation, upsert } from './__test__/notesContractFixtures';

// A note created, moved or deleted from the page must ask for the same push a
// save does. The watcher only reports adds and changes, so without this a
// sidebar delete or move waits for the next poll (up to ~2 minutes).
describe('note mutations request a sync push', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _setLocalNoteStoreForTest(null);
  });

  it('after a successful create', async () => {
    const save = vi.fn(async () =>
      mutation({ upserted: [upsert('Untitled')], finalId: 'Untitled' }),
    );
    _setLocalNoteStoreForTest(fakeStore({ save }));
    await createNote('Untitled', '');
    expect(mocks.notifySaved).toHaveBeenCalledOnce();
  });

  it('after a successful move', async () => {
    const move = vi.fn(async () =>
      mutation({ removed: ['Old'], upserted: [upsert('New')], finalId: 'New' }),
    );
    _setLocalNoteStoreForTest(fakeStore({ move }));
    await moveNote('Old', 'New');
    expect(mocks.notifySaved).toHaveBeenCalledOnce();
  });

  it('after a successful delete', async () => {
    _setLocalNoteStoreForTest(
      fakeStore({ delete: vi.fn(async () => mutation({ removed: ['Gone'] })) }),
    );
    await deleteNote('Gone');
    expect(mocks.notifySaved).toHaveBeenCalledOnce();
  });

  it('not when the store call fails', async () => {
    const fail = vi.fn(async () => {
      throw new Error('disk full');
    });
    _setLocalNoteStoreForTest(fakeStore({ save: fail, move: fail, delete: fail }));
    await expect(createNote('A', '')).rejects.toThrow();
    await expect(moveNote('A', 'B')).rejects.toThrow();
    await expect(deleteNote('A')).rejects.toThrow();
    expect(mocks.notifySaved).not.toHaveBeenCalled();
  });

  it('not when a move is a no-op', async () => {
    await moveNote('Same', 'Same');
    expect(mocks.notifySaved).not.toHaveBeenCalled();
  });

  it('not when a sync result is projected (that would loop)', async () => {
    _setLocalNoteStoreForTest(
      fakeStore({ refreshExternalChanges: vi.fn(async () => mutation({ removed: ['Gone'] })) }),
    );
    await refreshNotesAfterSync([], ['Gone'], []);
    expect(mocks.notifySaved).not.toHaveBeenCalled();
  });
});
