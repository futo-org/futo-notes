/**
 * "Export to PDF…": a Save-as dialog, then the window's web view printed to that file by
 * the OS's own print-to-PDF (`export_note_pdf`, apps/tauri/src-tauri/src/pdf_export.rs),
 * as one OS capability. Components never reach for the dialog or the command themselves
 * (`just check-platform-discipline`).
 *
 * The dialog opens in Documents the first time, then in the folder the last export went to,
 * for as long as the app runs. It never starts in the vault: a PDF saved there would join the
 * notes and sync.
 */
import { invoke } from './invoke';

export interface ExportPdfRequest {
  /** Pre-filled filename, extension included. */
  suggestedName: string;
  /** Shown as the file-type filter's name; already localized by the caller. */
  filterName: string;
  /** Written as the PDF's document title. */
  title: string;
  /** Called once a destination is chosen, before printing: the page makes itself whole. */
  prepare: () => Promise<void>;
  /**
   * Where to write, in place of the dialog: the agent's `ExportNoteToPdf`. Never over an
   * existing file — the dialog would have asked before replacing one.
   */
  path?: string;
}

let lastFolder: string | null = null;

/**
 * Returns `true` when the PDF was written, `false` when the person canceled.
 * A cancel is an outcome, not a failure; anything else throws.
 */
export async function exportPdf(request: ExportPdfRequest): Promise<boolean> {
  if (request.path !== undefined) {
    const { exists } = await import('@tauri-apps/plugin-fs');
    if (await exists(request.path)) throw new Error(`${request.path} already exists`);
  }
  const path = request.path ?? (await pickPath(request));
  if (typeof path !== 'string') return false;
  const { dirname } = await import('@tauri-apps/api/path');
  lastFolder = await dirname(path);
  await request.prepare();
  // Every engine names its PDF after the page's title: for the print, the note's.
  const windowTitle = document.title;
  document.title = request.title;
  try {
    await invoke<void>('export_note_pdf', { path, title: request.title });
  } finally {
    document.title = windowTitle;
  }
  return true;
}

async function pickPath(request: ExportPdfRequest): Promise<string | null> {
  const [{ save }, { documentDir, join }] = await Promise.all([
    import('@tauri-apps/plugin-dialog'),
    import('@tauri-apps/api/path'),
  ]);
  const folder = lastFolder ?? (await documentDir());
  return save({
    defaultPath: await join(folder, request.suggestedName),
    filters: [{ name: request.filterName, extensions: ['pdf'] }],
  });
}
