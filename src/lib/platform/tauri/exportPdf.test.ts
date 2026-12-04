// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ExportPdfRequest } from '../pdfExport';

const invoke = vi.fn();
const save = vi.fn();

vi.mock('./invoke', () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: (...args: unknown[]) => save(...args) }));
vi.mock('@tauri-apps/api/path', () => ({
  documentDir: async () => '/home/me/Documents',
  join: async (...parts: string[]) => parts.join('/'),
}));

const { exportPdf } = await import('./exportPdf');

function request(overrides: Partial<ExportPdfRequest> = {}): ExportPdfRequest {
  return {
    suggestedName: 'Roadmap.pdf',
    filterName: 'PDF',
    title: 'Roadmap',
    prepare: vi.fn(async () => ({ links: [], restore: () => {} })),
    stillOpen: () => true,
    ...overrides,
  };
}

/** The native side as it answers a working export; `ready` is `note_pdf_export_ready`'s. */
function nativeSide(ready: () => Promise<unknown> = async () => undefined) {
  invoke.mockImplementation(async (command: string) => {
    switch (command) {
      case 'note_pdf_export_ready':
        return ready();
      case 'note_pdf_destination':
        return 'unix:1:2:3:4.5';
      case 'export_note_pdf':
        return { kind: 'staged', job: 7 };
      case 'publish_note_pdf':
        return { folder: '/home/me/Documents' };
      default:
        throw new Error(`unexpected ${command}`);
    }
  });
}

beforeEach(() => {
  invoke.mockReset();
  save.mockReset();
});

describe('exportPdf (Tauri)', () => {
  it('answers busy before any dialog while the native side still waits on a print', async () => {
    // A print that timed out on the page's side is still running natively.
    nativeSide(async () => Promise.reject({ reason: 'busy' }));
    const asked = request();

    await expect(exportPdf(asked)).resolves.toBe('busy');
    expect(save).not.toHaveBeenCalled();
    expect(asked.prepare).not.toHaveBeenCalled();
    expect(invoke.mock.calls.map(([command]) => command)).toEqual(['note_pdf_export_ready']);
  });

  it('replaces only the file the dialog closed on, by its identity', async () => {
    nativeSide();
    save.mockResolvedValue('/home/me/Documents/Roadmap.pdf');

    await expect(exportPdf(request())).resolves.toBe('written');
    expect(invoke).toHaveBeenCalledWith('note_pdf_destination', {
      path: '/home/me/Documents/Roadmap.pdf',
    });
    expect(invoke).toHaveBeenCalledWith(
      'export_note_pdf',
      expect.objectContaining({ replacing: 'unix:1:2:3:4.5' }),
    );
  });

  it('never replaces a file at a path given without the dialog', async () => {
    nativeSide();

    await expect(exportPdf(request({ path: '/tmp/Roadmap.pdf' }))).resolves.toBe('written');
    expect(save).not.toHaveBeenCalled();
    expect(invoke).not.toHaveBeenCalledWith('note_pdf_destination', expect.anything());
    expect(invoke).toHaveBeenCalledWith(
      'export_note_pdf',
      expect.objectContaining({ path: '/tmp/Roadmap.pdf', replacing: null }),
    );
  });
});
