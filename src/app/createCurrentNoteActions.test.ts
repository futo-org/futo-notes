import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  confirmDialog: vi.fn(),
  deleteNote: vi.fn(),
  moveNote: vi.fn(),
  getNoteById: vi.fn(),
  getSaveIdentityChange: vi.fn(),
  /** The files the PDF export wrote and did not remove. */
  disk: new Set<string>(),
  /** Runs while the native print is writing the PDF. */
  duringPrint: vi.fn(),
  removeFile: vi.fn(),
  invoke: vi.fn(),
}));

vi.mock('$lib/platform', () => ({ isTauri: false, getPlatformFS: vi.fn() }));
// The real export, over a fake disk and print: what it writes and removes is the outcome.
vi.mock('$lib/platform/tauri', async () => ({
  getConfig: vi.fn(),
  exportPdf: (await import('$lib/platform/tauri/exportPdf')).exportPdf,
}));
vi.mock('$lib/platform/tauri/invoke', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/plugin-fs', () => ({
  exists: async (path: string) => mocks.disk.has(path),
  remove: mocks.removeFile,
}));
vi.mock('@tauri-apps/api/path', () => ({
  dirname: async (path: string) => path.slice(0, path.lastIndexOf('/')),
}));
vi.mock('$shared/dialogs/confirmDialog', () => ({ confirmDialog: mocks.confirmDialog }));
vi.mock('$features/notes/notes.svelte', () => ({
  deleteNote: mocks.deleteNote,
  moveNote: mocks.moveNote,
  getNoteById: mocks.getNoteById,
  getSaveIdentityChange: mocks.getSaveIdentityChange,
}));

import { createCurrentNoteActions } from './createCurrentNoteActions.svelte';

function makeActions(overrides: Partial<Parameters<typeof createCurrentNoteActions>[0]> = {}) {
  return createCurrentNoteActions({
    getActiveNoteId: () => 'Projects/Roadmap',
    getActiveTitle: () => 'Roadmap',
    prepareForPrint: async () => ({ links: [], restore: () => {} }),
    getNoteSwitches: () => 0,
    runWithActiveNoteLock: async <T>(operation: () => Promise<T>) => operation(),
    showToast: vi.fn(),
    onDeleted: vi.fn(),
    onActiveNoteDeleted: vi.fn(),
    ...overrides,
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.disk.clear();
  mocks.invoke.mockImplementation(async (_command: string, args: { path: string }) => {
    mocks.disk.add(args.path);
    mocks.duringPrint();
  });
  mocks.removeFile.mockImplementation(async (path: string) => {
    mocks.disk.delete(path);
  });
  mocks.getNoteById.mockImplementation((id: string) => ({ id }));
  mocks.getSaveIdentityChange.mockReturnValue(null);
});

describe('createCurrentNoteActions', () => {
  it('confirms before deleting the active note and reports the completed action', async () => {
    mocks.confirmDialog.mockResolvedValue(true);
    const showToast = vi.fn();
    const runWithActiveNoteLock = vi.fn(async <T>(operation: () => Promise<T>) => operation());
    const onDeleted = vi.fn();
    const onActiveNoteDeleted = vi.fn();
    const actions = makeActions({
      runWithActiveNoteLock,
      showToast,
      onDeleted,
      onActiveNoteDeleted,
    });

    await actions.deleteCurrentNote();

    expect(mocks.confirmDialog).toHaveBeenCalledWith(
      'Delete this note? This action cannot be undone.',
      { title: 'Delete note', kind: 'warning' },
    );
    expect(mocks.deleteNote).toHaveBeenCalledWith('Projects/Roadmap');
    expect(onDeleted).toHaveBeenCalledWith('Projects/Roadmap');
    expect(runWithActiveNoteLock).toHaveBeenCalledOnce();
    expect(onActiveNoteDeleted).toHaveBeenCalledOnce();
    expect(runWithActiveNoteLock.mock.invocationCallOrder[0]).toBeLessThan(
      mocks.deleteNote.mock.invocationCallOrder[0],
    );
    expect(mocks.deleteNote.mock.invocationCallOrder[0]).toBeLessThan(
      onActiveNoteDeleted.mock.invocationCallOrder[0],
    );
    expect(showToast).toHaveBeenCalledWith({ path: 'notes.deleted' });
  });

  it('shows a failure toast and does not reject when the move fails', async () => {
    mocks.moveNote.mockRejectedValue(new Error('A note with that name already exists'));
    const showToast = vi.fn();
    const actions = makeActions({ showToast });

    await expect(actions.moveToFolder('Archive')).resolves.toBeUndefined();

    expect(showToast).toHaveBeenCalledWith({ path: 'notes.errors.moveFailed' });
  });
});

describe('createCurrentNoteActions note targeting', () => {
  it('ignores a save that renamed some other note', async () => {
    mocks.getSaveIdentityChange.mockReturnValue({ from: 'Something else', to: 'Its new name' });
    mocks.confirmDialog.mockResolvedValue(true);
    mocks.getNoteById.mockImplementation((id: string) =>
      id === 'Its new name' ? { id } : undefined,
    );
    const showToast = vi.fn();
    const actions = makeActions({ getActiveNoteId: () => 'Doomed', showToast });

    await actions.deleteCurrentNote();

    expect(mocks.deleteNote).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith({ path: 'notes.unavailable' });
  });

  it('deletes the picked note, not one navigated to while the flush ran', async () => {
    let activeId: string = 'Doomed';
    mocks.confirmDialog.mockResolvedValue(true);
    mocks.getNoteById.mockImplementation((id: string) => (id === 'Doomed' ? { id } : undefined));
    const runWithActiveNoteLock = vi.fn(async <T>(operation: () => Promise<T>) => {
      activeId = 'Innocent';
      return operation();
    });
    const actions = makeActions({ getActiveNoteId: () => activeId, runWithActiveNoteLock });

    await actions.deleteCurrentNote();

    expect(mocks.deleteNote).toHaveBeenCalledExactlyOnceWith('Doomed');
  });

  it('keeps the note switched to while the confirm dialog was up open', async () => {
    let activeId: string = 'Doomed';
    mocks.getNoteById.mockImplementation((id: string) => ({ id }));
    mocks.confirmDialog.mockImplementation(async () => {
      activeId = 'Bystander';
      return true;
    });
    const onDeleted = vi.fn();
    const onActiveNoteDeleted = vi.fn();
    const actions = makeActions({
      getActiveNoteId: () => activeId,
      onDeleted,
      onActiveNoteDeleted,
    });

    await actions.deleteCurrentNote();

    expect(mocks.deleteNote).toHaveBeenCalledExactlyOnceWith('Doomed');
    expect(onDeleted).toHaveBeenCalledExactlyOnceWith('Doomed');
    expect(onActiveNoteDeleted).not.toHaveBeenCalled();
  });

  it('deletes the id the flush minted for an unsaved draft, not the note switched to', async () => {
    let activeId: string | null = null;
    mocks.confirmDialog.mockResolvedValue(true);
    mocks.getNoteById.mockImplementation((id: string) =>
      id === 'Fresh draft' || id === 'Bystander' ? { id } : undefined,
    );
    const runWithActiveNoteLock = vi.fn(async <T>(operation: () => Promise<T>) => {
      mocks.getSaveIdentityChange.mockReturnValue({ from: null, to: 'Fresh draft' });
      activeId = 'Bystander';
      return operation();
    });
    const actions = makeActions({ getActiveNoteId: () => activeId, runWithActiveNoteLock });

    await actions.deleteCurrentNote();

    expect(mocks.deleteNote).toHaveBeenCalledExactlyOnceWith('Fresh draft');
  });

  it('deletes nothing when the picked note vanished without the flush renaming it', async () => {
    let activeId: string | null = 'Doomed';
    mocks.confirmDialog.mockResolvedValue(true);
    mocks.getNoteById.mockImplementation((id: string) => (id === 'Bystander' ? { id } : undefined));
    const runWithActiveNoteLock = vi.fn(async <T>(operation: () => Promise<T>) => {
      activeId = 'Bystander';
      return operation();
    });
    const onDeleted = vi.fn();
    const showToast = vi.fn();
    const actions = makeActions({
      getActiveNoteId: () => activeId,
      runWithActiveNoteLock,
      showToast,
      onDeleted,
    });

    await actions.deleteCurrentNote();

    expect(mocks.deleteNote).not.toHaveBeenCalled();
    expect(onDeleted).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith({ path: 'notes.unavailable' });
  });

  it('moves the picked note, not one navigated to while the flush ran', async () => {
    let activeId: string = 'Mover';
    mocks.getNoteById.mockImplementation((id: string) => (id === 'Mover' ? { id } : undefined));
    const runWithActiveNoteLock = vi.fn(async <T>(operation: () => Promise<T>) => {
      activeId = 'Bystander';
      return operation();
    });
    mocks.moveNote.mockResolvedValue({ id: 'Work/Mover', mtime: 1 });
    const actions = makeActions({ getActiveNoteId: () => activeId, runWithActiveNoteLock });

    await actions.moveToFolder('Work');

    expect(mocks.moveNote).toHaveBeenCalledWith('Mover', 'Work/Mover');
  });

  it('flushes a pending save before moving and uses the post-save note id', async () => {
    let activeId = 'Projects/Roadmap';
    const runWithActiveNoteLock = vi.fn(async <T>(operation: () => Promise<T>) => {
      activeId = 'Projects/Renamed roadmap';
      mocks.getSaveIdentityChange.mockReturnValue({
        from: 'Projects/Roadmap',
        to: 'Projects/Renamed roadmap',
      });
      return operation();
    });
    mocks.getNoteById.mockImplementation((id: string) =>
      id === 'Projects/Renamed roadmap' ? { id } : undefined,
    );
    mocks.moveNote.mockResolvedValue({ id: 'Archive/Renamed roadmap', mtime: 1 });
    const actions = makeActions({
      getActiveNoteId: () => activeId,
      runWithActiveNoteLock,
    });

    await actions.moveToFolder('Archive');

    expect(runWithActiveNoteLock).toHaveBeenCalledOnce();
    expect(mocks.moveNote).toHaveBeenCalledWith(
      'Projects/Renamed roadmap',
      'Archive/Renamed roadmap',
    );
    expect(runWithActiveNoteLock.mock.invocationCallOrder[0]).toBeLessThan(
      mocks.moveNote.mock.invocationCallOrder[0],
    );
  });
});

describe('createCurrentNoteActions Export to PDF', () => {
  const PDF = '/home/me/Documents/Roadmap.pdf';
  const NOTE_CHANGED = {
    path: 'notes.errors.exportPdfFailed',
    arguments: { detail: 'the open note changed during the export' },
  };

  beforeEach(() => {
    // The print names its PDF after the page's title.
    vi.stubGlobal('document', { title: 'FUTO Notes' });
    return () => vi.unstubAllGlobals();
  });

  it('writes the PDF and says so when the note stays open', async () => {
    const showToast = vi.fn();
    const restore = vi.fn();
    const links = [{ text: 'site', url: 'https://example.com', before: '\nSee ', after: '.\n' }];
    const actions = makeActions({
      showToast,
      getNoteSwitches: () => 3,
      prepareForPrint: async () => ({ links, restore }),
    });

    await expect(actions.exportToPdf(PDF)).resolves.toEqual({ kind: 'written' });

    expect(mocks.invoke).toHaveBeenCalledExactlyOnceWith('export_note_pdf', {
      path: PDF,
      title: 'Roadmap',
      links,
    });
    expect([...mocks.disk]).toEqual([PDF]);
    expect(showToast).toHaveBeenCalledExactlyOnceWith({ path: 'notes.exportedToPdf' });
    expect(restore).toHaveBeenCalledOnce();
  });

  it('puts the page back after a print that fails', async () => {
    const restore = vi.fn();
    mocks.duringPrint.mockImplementationOnce(() => {
      expect(restore).not.toHaveBeenCalled();
      throw new Error('printer gone');
    });
    const actions = makeActions({ prepareForPrint: async () => ({ links: [], restore }) });

    await expect(actions.exportToPdf(PDF)).resolves.toEqual({
      kind: 'failed',
      reason: 'printer gone',
    });

    expect(restore).toHaveBeenCalledOnce();
  });

  it('prints nothing when another note opens while the page gets ready', async () => {
    let switches = 0;
    const showToast = vi.fn();
    const restore = vi.fn();
    const actions = makeActions({
      showToast,
      getNoteSwitches: () => switches,
      prepareForPrint: async () => {
        switches += 2;
        return { links: [], restore };
      },
    });

    const outcome = await actions.exportToPdf(PDF);

    expect(outcome).toEqual({ kind: 'failed', reason: NOTE_CHANGED.arguments.detail });
    expect(restore).toHaveBeenCalledOnce();
    expect(mocks.invoke).not.toHaveBeenCalled();
    expect(mocks.disk.size).toBe(0);
    expect(showToast).toHaveBeenCalledExactlyOnceWith(NOTE_CHANGED);
  });

  it('removes the PDF it wrote when the note is switched away and back while it prints', async () => {
    let switches = 0;
    // To another note and back: the same note is open again, but the print may have drawn
    // the other one's body.
    mocks.duringPrint.mockImplementation(() => {
      switches += 4;
    });
    const showToast = vi.fn();
    const actions = makeActions({ showToast, getNoteSwitches: () => switches });

    const outcome = await actions.exportToPdf(PDF);

    expect(outcome).toEqual({ kind: 'failed', reason: NOTE_CHANGED.arguments.detail });
    expect(mocks.invoke).toHaveBeenCalledOnce();
    expect(mocks.removeFile).toHaveBeenCalledExactlyOnceWith(PDF);
    expect(mocks.disk.size).toBe(0);
    expect(showToast).toHaveBeenCalledExactlyOnceWith(NOTE_CHANGED);
  });

  /** The print answers `blank` this many times, then writes: as the Linux command does, a
   *  blank print leaves no file. */
  function blankPrints(times: number): void {
    let left = times;
    mocks.invoke.mockImplementation(async (_command: string, args: { path: string }) => {
      if (left-- > 0) return 'blank';
      mocks.disk.add(args.path);
      return 'written';
    });
  }

  it('prints a blank print again from a page made ready again, and says it is written', async () => {
    blankPrints(1);
    const showToast = vi.fn();
    const restores = [vi.fn(), vi.fn()];
    let prepared = 0;
    const actions = makeActions({
      showToast,
      prepareForPrint: async () => {
        // The first page is put back before the page gets ready again.
        if (prepared === 1) expect(restores[0]).toHaveBeenCalledOnce();
        return { links: [], restore: restores[prepared++] };
      },
    });

    await expect(actions.exportToPdf(PDF)).resolves.toEqual({ kind: 'written' });

    expect(prepared).toBe(2);
    expect(mocks.invoke).toHaveBeenCalledTimes(2);
    expect([...mocks.disk]).toEqual([PDF]);
    expect(restores[0]).toHaveBeenCalledOnce();
    expect(restores[1]).toHaveBeenCalledOnce();
    expect(showToast).toHaveBeenCalledExactlyOnceWith({ path: 'notes.exportedToPdf' });
  });

  it('reports a print that comes out blank twice, and leaves no PDF', async () => {
    blankPrints(2);
    const showToast = vi.fn();
    const restore = vi.fn();
    const actions = makeActions({
      showToast,
      prepareForPrint: async () => ({ links: [], restore }),
    });

    const outcome = await actions.exportToPdf(PDF);

    const reason = 'the printed pages came out blank; try again';
    expect(outcome).toEqual({ kind: 'failed', reason });
    expect(mocks.invoke).toHaveBeenCalledTimes(2);
    expect(mocks.disk.size).toBe(0);
    expect(restore).toHaveBeenCalledTimes(2);
    expect(showToast).toHaveBeenCalledExactlyOnceWith({
      path: 'notes.errors.exportPdfFailed',
      arguments: { detail: reason },
    });
  });
});
