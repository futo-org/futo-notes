// Export to PDF from the open note's menu (docs/spec/list/export-pdf.md).
import { beforeEach, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  /** What is on disk where PDFs are saved: path → contents. */
  disk: new Map<string, string>(),
  /** Printed PDFs the native side holds privately until the page publishes or discards them. */
  staged: new Map<number, { path: string; replacing: string | null }>(),
  /** Runs while the native print is writing the PDF; answering 'blank' prints blank. */
  duringPrint: vi.fn(),
  /** The save dialog: the path picked, or null when canceled. */
  save: vi.fn(),
  /** Tauri's Documents folder: it rejects where none is named (Linux with no XDG one). */
  documentDir: vi.fn(async () => '/home/me/Documents'),
  invoke: vi.fn(),
}));

// The desktop platform's real export, over a fake disk and print: what ends up on disk is
// the outcome.
vi.mock('$lib/platform', async () => {
  const { exportPdf } = await import('$lib/platform/tauri/exportPdf');
  return {
    isTauri: false,
    getPlatformFS: async () => ({ exportPdf }),
    PdfExportError: (await import('$lib/platform/pdfExport')).PdfExportError,
  };
});
vi.mock('$lib/platform/tauri', () => ({ getConfig: vi.fn() }));
vi.mock('$lib/platform/tauri/invoke', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: mocks.save }));
vi.mock('@tauri-apps/api/path', () => ({
  documentDir: mocks.documentDir,
  join: async (...parts: string[]) => parts.join('/'),
}));
vi.mock('$shared/dialogs/confirmDialog', () => ({ confirmDialog: vi.fn() }));
vi.mock('$features/notes/notes.svelte', () => ({
  deleteNote: vi.fn(),
  moveNote: vi.fn(),
  getNoteById: vi.fn(),
  getSaveIdentityChange: vi.fn(),
}));

import { createCurrentNoteActions } from './createCurrentNoteActions.svelte';

/** The native export commands (apps/tauri/src-tauri/src/pdf_export.rs) over `mocks.disk`: a
 *  print goes to a private file, and only a publish puts it where it was asked for. */
function fakeNative() {
  let jobs = 0;
  return async (command: string, args: Record<string, unknown>) => {
    if (command === 'export_note_pdf') {
      const path = args.path as string;
      // A file's identity, in this fake disk: what it holds.
      const replacing = args.replacing as string | null;
      if (mocks.disk.has(path) && mocks.disk.get(path) !== replacing) throw { reason: 'exists' };
      if ((await mocks.duringPrint(args)) === 'blank') return { kind: 'blank' };
      mocks.staged.set(++jobs, { path, replacing });
      return { kind: 'staged', job: jobs };
    }
    if (command === 'publish_note_pdf') {
      const staged = mocks.staged.get(args.job as number);
      mocks.staged.delete(args.job as number);
      if (!staged) throw { reason: 'writeFailed' };
      if (mocks.disk.has(staged.path) && mocks.disk.get(staged.path) !== staged.replacing) {
        throw { reason: 'exists' };
      }
      mocks.disk.set(staged.path, 'printed');
      return { folder: staged.path.slice(0, staged.path.lastIndexOf('/')) };
    }
    if (command === 'note_pdf_export_ready') return;
    if (command === 'note_pdf_destination') return mocks.disk.get(args.path as string) ?? null;
    if (command === 'discard_note_pdf') {
      mocks.staged.delete(args.job as number);
      return;
    }
    throw new Error(`unexpected command ${command}`);
  };
}

function makeActions(overrides: Partial<Parameters<typeof createCurrentNoteActions>[0]> = {}) {
  return createCurrentNoteActions({
    getActiveNoteId: () => 'Projects/Roadmap',
    getActiveTitle: () => 'Roadmap',
    prepareForPrint: async () => ({ links: [], restore: () => {} }),
    getNoteSwitches: () => 0,
    getPrintAttachment: () => ({ noteId: 'Projects/Roadmap', generation: 1 }),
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
  mocks.staged.clear();
  mocks.invoke.mockImplementation(fakeNative());
});

const PDF = '/home/me/Documents/Roadmap.pdf';
const failed = (detail: string) => ({
  path: 'notes.errors.exportPdfFailed',
  arguments: { detail },
});
const NOTE_CHANGED = 'the open note changed during the export';

beforeEach(() => {
  // The print names its PDF after the page's title.
  vi.stubGlobal('document', { title: 'FUTO Notes' });
  return () => vi.unstubAllGlobals();
});

it('is offered where the platform can print a page to a file', async () => {
  const actions = makeActions();
  await vi.waitFor(() => expect(actions.canExportPdf).toBe(true));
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

  expect(mocks.invoke.mock.calls).toEqual([
    ['note_pdf_export_ready'],
    ['export_note_pdf', { path: PDF, title: 'Roadmap', links, replacing: null }],
    ['publish_note_pdf', { job: 1 }],
  ]);
  expect([...mocks.disk]).toEqual([[PDF, 'printed']]);
  expect(showToast).toHaveBeenCalledExactlyOnceWith({ path: 'notes.exportedToPdf' });
  expect(restore).toHaveBeenCalledOnce();
  expect(document.title).toBe('FUTO Notes');
});

it('puts the page back after a print that fails, and says why in the catalog words', async () => {
  const restore = vi.fn();
  const showToast = vi.fn();
  mocks.duringPrint.mockImplementationOnce(() => {
    expect(restore).not.toHaveBeenCalled();
    throw { reason: 'printFailed', detail: 'printer gone' };
  });
  const actions = makeActions({
    showToast,
    prepareForPrint: async () => ({ links: [], restore }),
  });

  const reason = "the system couldn't print the note (printer gone)";
  await expect(actions.exportToPdf(PDF)).resolves.toEqual({ kind: 'failed', reason });
  expect(restore).toHaveBeenCalledOnce();
  expect(showToast).toHaveBeenCalledExactlyOnceWith(failed(reason));
});

it('says a print that timed out in the catalog words', async () => {
  mocks.duringPrint.mockImplementationOnce(() => {
    throw { reason: 'timeout' };
  });
  await expect(makeActions().exportToPdf(PDF)).resolves.toEqual({
    kind: 'failed',
    reason: 'printing took too long',
  });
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

  expect(outcome).toEqual({ kind: 'failed', reason: NOTE_CHANGED });
  expect(restore).toHaveBeenCalledOnce();
  expect(mocks.invoke.mock.calls).toEqual([['note_pdf_export_ready']]);
  expect(mocks.disk.size).toBe(0);
  expect(showToast).toHaveBeenCalledExactlyOnceWith(failed(NOTE_CHANGED));
});

it('discards the PDF it printed when the note is switched away and back while it prints', async () => {
  let switches = 0;
  // To another note and back: the same note is open again, but the print may have drawn
  // the other one's body.
  mocks.duringPrint.mockImplementation(() => {
    switches += 4;
  });
  const showToast = vi.fn();
  const actions = makeActions({ showToast, getNoteSwitches: () => switches });

  const outcome = await actions.exportToPdf(PDF);

  expect(outcome).toEqual({ kind: 'failed', reason: NOTE_CHANGED });
  expect(mocks.invoke).toHaveBeenLastCalledWith('discard_note_pdf', { job: 1 });
  expect(mocks.disk.size).toBe(0);
  expect(mocks.staged.size).toBe(0);
  expect(showToast).toHaveBeenCalledExactlyOnceWith(failed(NOTE_CHANGED));
});

it('keeps the PDF already there when the note changes while its replacement prints', async () => {
  mocks.disk.set(PDF, 'the PDF from last week');
  mocks.save.mockResolvedValue(PDF);
  let switches = 0;
  mocks.duringPrint.mockImplementation(() => {
    switches += 2;
  });
  const actions = makeActions({ getNoteSwitches: () => switches });

  await expect(actions.exportToPdf()).resolves.toEqual({ kind: 'failed', reason: NOTE_CHANGED });

  expect(mocks.disk.get(PDF)).toBe('the PDF from last week');
  expect(mocks.staged.size).toBe(0);
});

it('replaces a PDF the save dialog confirmed replacing once the print is done', async () => {
  mocks.disk.set(PDF, 'the PDF from last week');
  mocks.save.mockResolvedValue(PDF);

  await expect(makeActions().exportToPdf()).resolves.toEqual({ kind: 'written' });

  expect(mocks.invoke).toHaveBeenCalledWith(
    'export_note_pdf',
    expect.objectContaining({ replacing: 'the PDF from last week' }),
  );
  expect(mocks.disk.get(PDF)).toBe('printed');
});

it('never replaces another file put in place of the one the dialog asked about', async () => {
  mocks.disk.set(PDF, 'the PDF from last week');
  mocks.save.mockResolvedValue(PDF);
  mocks.duringPrint.mockImplementation(() => {
    mocks.disk.set(PDF, 'put there by another app');
  });

  await expect(makeActions().exportToPdf()).resolves.toEqual({
    kind: 'failed',
    reason: 'a file with that name is already there',
  });
  expect(mocks.disk.get(PDF)).toBe('put there by another app');
  expect(mocks.staged.size).toBe(0);
});

it('never replaces a file made after the dialog chose a name nothing had', async () => {
  // Another app saves a file under the chosen name while the note gets ready and prints:
  // nobody confirmed replacing it.
  mocks.save.mockResolvedValue(PDF);
  mocks.duringPrint.mockImplementation(() => {
    mocks.disk.set(PDF, 'made by another app');
  });

  await expect(makeActions().exportToPdf()).resolves.toEqual({
    kind: 'failed',
    reason: 'a file with that name is already there',
  });
  expect(mocks.disk.get(PDF)).toBe('made by another app');
  expect(mocks.staged.size).toBe(0);
});

it('never prints over a file at a path given without the dialog', async () => {
  mocks.disk.set(PDF, 'the PDF from last week');

  await expect(makeActions().exportToPdf(PDF)).resolves.toEqual({
    kind: 'failed',
    reason: 'a file with that name is already there',
  });
  expect(mocks.disk.get(PDF)).toBe('the PDF from last week');
});

it('refuses to export while the editor is between notes or holds another one', async () => {
  for (const attachment of [null, { noteId: 'Elsewhere', generation: 4 }]) {
    const showToast = vi.fn();
    const actions = makeActions({ showToast, getPrintAttachment: () => attachment });

    const reason = 'the note is still opening; try again';
    await expect(actions.exportToPdf()).resolves.toEqual({ kind: 'failed', reason });
    expect(showToast).toHaveBeenCalledExactlyOnceWith(failed(reason));
  }
  expect(mocks.save).not.toHaveBeenCalled();
  expect(mocks.invoke).not.toHaveBeenCalled();
});

it('discards the print when the editor attaches the note again while it prints', async () => {
  let generation = 1;
  mocks.duringPrint.mockImplementation(() => {
    generation += 1;
  });
  const actions = makeActions({
    getPrintAttachment: () => ({ noteId: 'Projects/Roadmap', generation }),
  });

  await expect(actions.exportToPdf(PDF)).resolves.toEqual({ kind: 'failed', reason: NOTE_CHANGED });
  expect(mocks.disk.size).toBe(0);
  expect(mocks.staged.size).toBe(0);
});

it('runs one export at a time and gives the window its title back', async () => {
  let printing!: () => void;
  mocks.duringPrint.mockImplementationOnce(
    () => new Promise<void>((resolve) => (printing = resolve)),
  );
  const showToast = vi.fn();
  const actions = makeActions({ showToast });

  const first = actions.exportToPdf(PDF);
  await vi.waitFor(() => expect(mocks.duringPrint).toHaveBeenCalledOnce());
  expect(document.title).toBe('Roadmap');
  const reason = 'another export is still finishing';
  await expect(actions.exportToPdf('/home/me/Documents/Other.pdf')).resolves.toEqual({
    kind: 'failed',
    reason,
  });
  expect(document.title).toBe('Roadmap');
  printing();

  await expect(first).resolves.toEqual({ kind: 'written' });
  expect(mocks.duringPrint).toHaveBeenCalledOnce();
  expect([...mocks.disk.keys()]).toEqual([PDF]);
  expect(document.title).toBe('FUTO Notes');
});

it('opens the dialog on the suggested name alone when there is no Documents folder', async () => {
  // A fresh module: no folder remembered from an earlier export.
  vi.resetModules();
  const { exportPdf } = await import('$lib/platform/tauri/exportPdf');
  mocks.documentDir.mockRejectedValueOnce(new Error('unknown path'));
  mocks.save.mockResolvedValueOnce('/home/me/Roadmap.pdf');

  await expect(
    exportPdf({
      suggestedName: 'Roadmap.pdf',
      filterName: 'PDF',
      title: 'Roadmap',
      prepare: async () => ({ links: [], restore: () => {} }),
      stillOpen: () => true,
    }),
  ).resolves.toBe('written');
  expect(mocks.save).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ defaultPath: 'Roadmap.pdf' }),
  );
  expect(mocks.disk.has('/home/me/Roadmap.pdf')).toBe(true);
});

it('opens the next dialog where the last saved PDF went, never after a failure or a given path', async () => {
  const dialogFolder = () => mocks.save.mock.lastCall?.[0].defaultPath;
  const actions = makeActions();
  mocks.save.mockResolvedValueOnce('/home/me/Exports/Roadmap.pdf');
  await actions.exportToPdf();

  mocks.duringPrint.mockImplementationOnce(() => {
    throw { reason: 'writeFailed' };
  });
  mocks.save.mockResolvedValueOnce('/mnt/gone/Roadmap.pdf');
  await actions.exportToPdf();
  await actions.exportToPdf('/srv/agents/Roadmap.pdf');

  mocks.save.mockResolvedValueOnce(null);
  await actions.exportToPdf();
  expect(dialogFolder()).toBe('/home/me/Exports/Roadmap.pdf');

  // A folder in the vault: the native side answers no folder to remember.
  const native = fakeNative();
  mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) =>
    command === 'publish_note_pdf'
      ? { ...(await native(command, args)), folder: null }
      : native(command, args),
  );
  mocks.save.mockResolvedValueOnce('/home/me/Notes/Roadmap.pdf');
  await actions.exportToPdf();
  mocks.save.mockResolvedValueOnce(null);
  await actions.exportToPdf();
  expect(dialogFolder()).toBe('/home/me/Exports/Roadmap.pdf');
});

it('prints a blank print again from a page made ready again, and says it is written', async () => {
  mocks.duringPrint.mockResolvedValueOnce('blank');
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
  expect(mocks.duringPrint).toHaveBeenCalledTimes(2);
  expect([...mocks.disk.keys()]).toEqual([PDF]);
  expect(restores[0]).toHaveBeenCalledOnce();
  expect(restores[1]).toHaveBeenCalledOnce();
  expect(showToast).toHaveBeenCalledExactlyOnceWith({ path: 'notes.exportedToPdf' });
});

it('reports a print that comes out blank twice, and leaves no PDF', async () => {
  mocks.duringPrint.mockResolvedValue('blank');
  const showToast = vi.fn();
  const restore = vi.fn();
  const actions = makeActions({
    showToast,
    prepareForPrint: async () => ({ links: [], restore }),
  });

  const outcome = await actions.exportToPdf(PDF);

  const reason = 'the printed pages came out blank; try again';
  expect(outcome).toEqual({ kind: 'failed', reason });
  expect(mocks.duringPrint).toHaveBeenCalledTimes(2);
  expect(mocks.disk.size).toBe(0);
  expect(restore).toHaveBeenCalledTimes(2);
  expect(showToast).toHaveBeenCalledExactlyOnceWith(failed(reason));
});

it('reports a note change during the second print of a blank one as a note change', async () => {
  let switches = 0;
  mocks.duringPrint.mockImplementation(() => {
    if (mocks.duringPrint.mock.calls.length === 2) switches += 2;
    return 'blank';
  });
  const actions = makeActions({ getNoteSwitches: () => switches });

  await expect(actions.exportToPdf(PDF)).resolves.toEqual({
    kind: 'failed',
    reason: NOTE_CHANGED,
  });
  expect(mocks.disk.size).toBe(0);
});
