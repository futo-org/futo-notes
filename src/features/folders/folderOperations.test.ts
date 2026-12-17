import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  applyLocalMutation: vi.fn(),
  createFolder: vi.fn(),
  deleteFolder: vi.fn(),
  notifySaved: vi.fn(),
  moveFolder: vi.fn(),
  rebaseOpenFolders: vi.fn(),
  renameFolder: vi.fn(),
}));

vi.mock('$lib/localNoteStore', () => ({
  getLocalNoteStoreSync: vi.fn(() => ({
    createFolder: mocks.createFolder,
    deleteFolder: mocks.deleteFolder,
    moveFolder: mocks.moveFolder,
    renameFolder: mocks.renameFolder,
  })),
}));
vi.mock('$features/notes/notes.svelte', () => ({
  _applyLocalMutation: mocks.applyLocalMutation,
}));
vi.mock('$features/sync/autoSync', () => ({ notifySaved: mocks.notifySaved }));
vi.mock('./folderExpansion.svelte', () => ({
  openFolderAndAncestors: vi.fn(),
  rebaseOpenFolders: mocks.rebaseOpenFolders,
  removeOpenFolderTree: vi.fn(),
}));

import {
  createFolder,
  deleteFolder,
  moveFolder,
  renameFolderInPlace,
  renameOrMoveFolder,
} from './folderOperations';

describe('renameOrMoveFolder', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('returns and applies the complete domain rename map from one store workflow', async () => {
    const mutation = {
      removed: ['Projects/Roadmap'],
      upserted: [],
      renamed: [{ from: 'Projects/Roadmap', to: 'Archive/Roadmap' }],
      folders: ['Archive'],
      finalId: null,
      finalFolder: 'Archive',
      relinked: [],
      warnings: [],
    };
    mocks.renameFolder.mockResolvedValue(mutation);

    const result = await renameOrMoveFolder('Projects', 'Archive', []);

    expect(mocks.renameFolder).toHaveBeenCalledOnce();
    expect(mocks.renameFolder).toHaveBeenCalledWith('Projects', 'Archive');
    expect(mocks.applyLocalMutation).toHaveBeenCalledWith(mutation);
    expect(result).toEqual({
      ok: true,
      renames: mutation.renamed,
      finalFolder: 'Archive',
    });
  });
});

describe('moveFolder', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('applies and rebases to the collision-resolved folder returned by the store', async () => {
    const mutation = {
      removed: ['Work/Note'],
      upserted: [],
      renamed: [{ from: 'Work/Note', to: 'Archive/Work-2/Note' }],
      folders: ['Archive', 'Archive/Work', 'Archive/Work-2'],
      finalId: null,
      finalFolder: 'Archive/Work-2',
      relinked: [],
      warnings: [],
    };
    mocks.moveFolder.mockResolvedValue(mutation);

    const result = await moveFolder('Work', 'Archive');

    expect(mocks.moveFolder).toHaveBeenCalledWith('Work', 'Archive');
    expect(mocks.applyLocalMutation).toHaveBeenCalledWith(mutation);
    expect(mocks.rebaseOpenFolders).toHaveBeenCalledWith('Work', 'Archive/Work-2');
    expect(result.finalFolder).toBe('Archive/Work-2');
  });
});

describe('renameFolderInPlace', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  // Regression: an empty name collapsed the destination path to the
  // parent, so the store was asked to rename the folder onto its own parent.
  it('rejects an empty name instead of renaming the folder onto its parent', async () => {
    const result = await renameFolderInPlace('Projects/Work', '   ', []);

    expect(result).toEqual({ ok: false, error: { path: 'folders.validation.empty' } });
    expect(mocks.renameFolder).not.toHaveBeenCalled();
  });

  it('rejects a case-insensitive sibling collision', async () => {
    await expect(renameFolderInPlace('Work', 'archive', ['Archive'])).resolves.toEqual({
      ok: false,
      error: { path: 'folders.duplicateName' },
    });
    expect(mocks.renameFolder).not.toHaveBeenCalled();
  });

  it('is a no-op when the name is unchanged', async () => {
    await expect(renameFolderInPlace('Projects/Work', 'Work', [])).resolves.toEqual({ ok: true });
    expect(mocks.renameFolder).not.toHaveBeenCalled();
  });

  it('renames within the current parent when the name is legal', async () => {
    const mutation = {
      removed: [],
      upserted: [],
      renamed: [{ from: 'Projects/Work/Note', to: 'Projects/Archive/Note' }],
      folders: ['Projects', 'Projects/Archive'],
      finalId: null,
      finalFolder: 'Projects/Archive',
      relinked: [],
      warnings: [],
    };
    mocks.renameFolder.mockResolvedValue(mutation);

    const result = await renameFolderInPlace('Projects/Work', ' Archive ', []);

    expect(mocks.renameFolder).toHaveBeenCalledWith('Projects/Work', 'Projects/Archive');
    expect(result.ok).toBe(true);
    expect(result.finalFolder).toBe('Projects/Archive');
  });
});

describe('createFolder', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('applies the committed folder projection', async () => {
    const mutation = {
      removed: [],
      upserted: [],
      renamed: [],
      folders: ['Projects'],
      finalId: null,
      finalFolder: null,
      relinked: [],
      warnings: [],
    };
    mocks.createFolder.mockResolvedValue(mutation);

    await expect(createFolder('', 'Projects', [])).resolves.toEqual({
      ok: true,
      path: 'Projects',
    });
    expect(mocks.applyLocalMutation).toHaveBeenCalledWith(mutation);
  });
});

// Folders are synced records, so a folder-only change has to ask for the same
// push a note save does; otherwise it waits for the next poll (up to ~2 min).
describe('folder operations request a sync push', () => {
  const mutation = {
    removed: [],
    upserted: [],
    renamed: [],
    folders: [],
    finalId: null,
    finalFolder: null,
    relinked: [],
    warnings: [],
  };

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('after a successful create', async () => {
    mocks.createFolder.mockResolvedValue(mutation);
    await createFolder('', 'Projects', []);
    expect(mocks.notifySaved).toHaveBeenCalledOnce();
  });

  it('after a rename that changed the folder path', async () => {
    mocks.renameFolder.mockResolvedValue({ ...mutation, finalFolder: 'Archive' });
    await renameFolderInPlace('Work', 'Archive', []);
    expect(mocks.notifySaved).toHaveBeenCalledOnce();
  });

  it('not after a rename the store reports left the folder where it was', async () => {
    mocks.renameFolder.mockResolvedValue({ ...mutation, finalFolder: 'Work' });
    await renameFolderInPlace('Work', 'Archive', []);
    expect(mocks.notifySaved).not.toHaveBeenCalled();
  });

  it('after a move that changed the folder path', async () => {
    mocks.moveFolder.mockResolvedValue({ ...mutation, finalFolder: 'Archive/Work' });
    await moveFolder('Work', 'Archive');
    expect(mocks.notifySaved).toHaveBeenCalledOnce();
  });

  it('not after a no-op move (the folder is already in that parent)', async () => {
    mocks.moveFolder.mockResolvedValue({ ...mutation, finalFolder: 'Projects/Work' });
    await moveFolder('Projects/Work', 'Projects');
    expect(mocks.notifySaved).not.toHaveBeenCalled();
  });

  it('after a successful delete', async () => {
    mocks.deleteFolder.mockResolvedValue(mutation);
    await deleteFolder('Work');
    expect(mocks.notifySaved).toHaveBeenCalledOnce();
  });

  it('not when the store call fails', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    mocks.createFolder.mockRejectedValue(new Error('disk full'));
    mocks.renameFolder.mockRejectedValue(new Error('disk full'));
    mocks.moveFolder.mockRejectedValue(new Error('disk full'));
    mocks.deleteFolder.mockRejectedValue(new Error('disk full'));
    await createFolder('', 'Projects', []);
    await renameFolderInPlace('Work', 'Archive', []);
    await moveFolder('Work', 'Archive');
    await deleteFolder('Work');
    expect(mocks.notifySaved).not.toHaveBeenCalled();
  });

  it('not when validation rejects the request', async () => {
    await createFolder('', '   ', []);
    await renameFolderInPlace('Work', '   ', []);
    expect(mocks.notifySaved).not.toHaveBeenCalled();
  });
});
