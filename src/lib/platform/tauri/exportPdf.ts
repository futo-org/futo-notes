/**
 * "Export to PDF…": a Save-as dialog, then the window's web view printed to that file by
 * the OS's own print-to-PDF (apps/tauri/src-tauri/src/pdf_export.rs), as one OS capability:
 * the Tauri `PlatformFS.exportPdf` (../pdfExport.ts). Components never reach for the dialog or
 * the commands themselves (`just check-platform-discipline`).
 *
 * The print goes to a private file of its own (`export_note_pdf`); only once the note it
 * printed is known to be still open is it moved onto the destination in one step
 * (`publish_note_pdf`), otherwise removed (`discard_note_pdf`). A file already there is never
 * destroyed or partly written, and only the very file the save dialog asked about is ever
 * replaced (`note_pdf_destination` names it as the dialog closes). One export runs at a time
 * per window, a print the native side still waits on included: `note_pdf_export_ready` says
 * so before any dialog opens.
 *
 * The dialog opens in Documents the first time (on the suggested name alone where there is no
 * Documents folder), then in the folder the last PDF it saved went to, for as long as the app
 * runs. It never starts in the vault: a PDF saved there would join
 * the notes and sync.
 */
import type {
  ExportPdfRequest,
  ExportPdfResult,
  PdfExportReason,
  PrintedLink,
  PrintReady,
} from '../pdfExport';
import { PdfExportError } from '../pdfExport';
import { invoke } from './invoke';

/** What `export_note_pdf` answers: the print, checked and held privately, or (Linux) every
 *  page came out blank and nothing is left. */
type Printed = { kind: 'staged'; job: number } | { kind: 'blank' };

/** Which file is at a path (`FileIdentity` in pdf_export/jobs/install.rs): opaque here, handed
 *  back to the native side as it came. */
type FileIdentity = string & { readonly __fileIdentity: unique symbol };

/** What `publish_note_pdf` answers: the folder the PDF went to, unless it is in the vault. */
interface Published {
  folder: string | null;
}

/** A blank print is printed once more, from a page made ready again, then reported. */
const PRINT_ATTEMPTS = 2;

let exporting = false;
let lastFolder: string | null = null;

export async function exportPdf(request: ExportPdfRequest): Promise<ExportPdfResult> {
  if (exporting) return 'busy';
  exporting = true;
  try {
    return await runExport(request);
  } finally {
    exporting = false;
  }
}

async function runExport(request: ExportPdfRequest): Promise<ExportPdfResult> {
  if (!(await nativeReady())) return 'busy';
  const fromDialog = request.path === undefined;
  const chosen =
    request.path === undefined ? await pickPath(request) : { path: request.path, replacing: null };
  if (chosen === null) return 'canceled';
  const { path, replacing } = chosen;
  let ready: PrintReady | null = await request.prepare();
  let job: number | null = null;
  try {
    for (let attempt = 1; ; attempt++) {
      if (!request.stillOpen()) return 'noteChanged';
      const printed = await printOnce(request, path, ready.links, replacing);
      if (printed.kind === 'staged') job = printed.job;
      if (!request.stillOpen()) return 'noteChanged';
      if (printed.kind === 'staged') break;
      if (attempt === PRINT_ATTEMPTS) return 'blank';
      const used: PrintReady = ready;
      ready = null;
      used.restore();
      ready = await request.prepare();
    }
    const used: PrintReady = ready;
    ready = null;
    used.restore();
    if (!request.stillOpen()) return 'noteChanged';
    const staged = job;
    job = null;
    const { folder } = await typed(invoke<Published>('publish_note_pdf', { job: staged }));
    if (fromDialog && folder !== null) lastFolder = folder;
    return 'written';
  } finally {
    ready?.restore();
    if (job !== null) {
      await typed(invoke('discard_note_pdf', { job })).catch((error: unknown) =>
        console.warn('Could not discard an unsaved PDF export', error),
      );
    }
  }
}

/** One print. Every engine names its PDF after the page's title: for the print, the note's.
 *  Only one export runs at a time, so the title put back is the window's own. */
async function printOnce(
  request: ExportPdfRequest,
  path: string,
  links: readonly PrintedLink[],
  replacing: FileIdentity | null,
): Promise<Printed> {
  const windowTitle = document.title;
  document.title = request.title;
  try {
    return await typed(
      invoke<Printed>('export_note_pdf', { path, title: request.title, links, replacing }),
    );
  } finally {
    document.title = windowTitle;
  }
}

/** A command's answer, its failure a typed reason (`PdfExportError` in pdf_export.rs). */
async function typed<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    if (typeof error === 'object' && error !== null && 'reason' in error) {
      const { reason, detail } = error as { reason: PdfExportReason; detail?: string };
      throw new PdfExportError(reason, detail);
    }
    throw error;
  }
}

/** Whether this window may start an export: not while the native side still waits on its
 *  last print (one that timed out here included), so a retry is told before any dialog. */
async function nativeReady(): Promise<boolean> {
  try {
    await typed(invoke('note_pdf_export_ready'));
    return true;
  } catch (error) {
    if (error instanceof PdfExportError && error.reason === 'busy') return false;
    throw error;
  }
}

/** Where the person chose to save, and which file was there as the dialog closed: the
 *  dialog asked before replacing that one, and only that very file may be replaced (another
 *  app's file put in its place, or a name nothing had, is never written over). */
async function pickPath(
  request: ExportPdfRequest,
): Promise<{ path: string; replacing: FileIdentity | null } | null> {
  const [{ save }, { documentDir, join }] = await Promise.all([
    import('@tauri-apps/plugin-dialog'),
    import('@tauri-apps/api/path'),
  ]);
  // Documents is only where the dialog prefers to start: with none (Linux with no XDG
  // Documents folder) it opens on the suggested name alone, and the person picks a folder.
  const folder = lastFolder ?? (await documentDir().catch(() => null));
  const path = await save({
    defaultPath:
      folder === null ? request.suggestedName : await join(folder, request.suggestedName),
    filters: [{ name: request.filterName, extensions: ['pdf'] }],
  });
  if (typeof path !== 'string') return null;
  const replacing = await typed(invoke<FileIdentity | null>('note_pdf_destination', { path }));
  return { path, replacing };
}
