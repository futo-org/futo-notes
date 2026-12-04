/**
 * "Export to PDF…": a Save-as dialog, then the window's web view printed to that file by
 * the OS's own print-to-PDF (apps/tauri/src-tauri/src/pdf_export.rs), as one OS capability.
 * Components never reach for the dialog or the commands themselves
 * (`just check-platform-discipline`).
 *
 * The print goes to a private file beside the destination (`export_note_pdf`); only once the
 * note it printed is known to be still open is it moved onto the destination in one step
 * (`publish_note_pdf`), otherwise removed (`discard_note_pdf`). A file already there is never
 * destroyed or partly written, and only one the save dialog asked about is ever replaced. One
 * export runs at a time.
 *
 * The dialog opens in Documents the first time (on the suggested name alone where there is no
 * Documents folder), then in the folder the last PDF it saved went to, for as long as the app
 * runs. It never starts in the vault: a PDF saved there would join
 * the notes and sync.
 */
import { invoke } from './invoke';

/**
 * A web link the page prints, in document order: its text as printed and its address.
 * WebView2 and WKWebView link every printed anchor in the PDF themselves; WebKitGTK links
 * none, so on Linux the command finds each link's text in the PDF and links it there.
 */
export interface PrintedLink {
  text: string;
  url: string;
  /**
   * The text printed just before the link in its line, to find it by: a few words, or none
   * where it is cut at something printed otherwise than its text. A line break first where it
   * reaches the line's start.
   */
  before: string;
  /** The text printed just after it, the same way: a line break last at the line's end. */
  after: string;
}

/** The page made whole for printing: the web links it prints, and what puts the page back
 *  once the export is over, however it ends. */
export interface PrintReady {
  links: readonly PrintedLink[];
  restore: () => void;
}

export interface ExportPdfRequest {
  /** Pre-filled filename, extension included. */
  suggestedName: string;
  /** Shown as the file-type filter's name; already localized by the caller. */
  filterName: string;
  /** Written as the PDF's document title. */
  title: string;
  /** Called once a destination is chosen, before printing: the page makes itself whole. */
  prepare: () => Promise<PrintReady>;
  /**
   * Where to write, in place of the dialog: the agent's `ExportNoteToPdf`. Never over an
   * existing file — the dialog would have asked before replacing one.
   */
  path?: string;
  /**
   * The note the export began on is still the one the window shows. Asked before each print
   * and after it (false: nothing is written), and once more just before the PDF is saved, so
   * no PDF pairs one note's title with another note's body.
   */
  stillOpen: () => boolean;
}

/** How an export ended: written, canceled in the dialog, given up because the open note
 *  changed while it ran, printed blank twice, or refused because another export is running
 *  in this window (nothing new on disk in each of those). A native failure throws
 *  `PdfExportError`. */
export type ExportPdfResult = 'written' | 'canceled' | 'noteChanged' | 'blank' | 'busy';

/** Why the native side failed an export (`Reason` in pdf_export.rs). */
export type PdfExportReason =
  | 'invalidPath'
  | 'exists'
  | 'busy'
  | 'webviewTooOld'
  | 'printFailed'
  | 'writeFailed'
  | 'timeout'
  | 'invalidOutput';

/** A native export failure: its reason, and the OS's or engine's own words when it gave any
 *  (never the app's own English, which the native side logs instead). */
export class PdfExportError extends Error {
  constructor(
    readonly reason: PdfExportReason,
    readonly detail?: string,
  ) {
    super(detail ? `${reason}: ${detail}` : reason);
    this.name = 'PdfExportError';
  }
}

/** What `export_note_pdf` answers: the print, checked and held privately, or (Linux) every
 *  page came out blank and nothing is left. */
type Printed = { kind: 'staged'; job: number } | { kind: 'blank' };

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
  const fromDialog = request.path === undefined;
  const chosen =
    request.path === undefined ? await pickPath(request) : { path: request.path, replace: false };
  if (chosen === null) return 'canceled';
  const { path, replace } = chosen;
  let ready: PrintReady | null = await request.prepare();
  let job: number | null = null;
  try {
    for (let attempt = 1; ; attempt++) {
      if (!request.stillOpen()) return 'noteChanged';
      const printed = await printOnce(request, path, ready.links, replace);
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
  replace: boolean,
): Promise<Printed> {
  const windowTitle = document.title;
  document.title = request.title;
  try {
    return await typed(
      invoke<Printed>('export_note_pdf', { path, title: request.title, links, replace }),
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

/** Where the person chose to save, and whether a file was there when they chose it: the
 *  dialog asked before replacing that one, and only that one may be replaced. A name nothing
 *  had is never written over a file another app makes there meanwhile. */
async function pickPath(
  request: ExportPdfRequest,
): Promise<{ path: string; replace: boolean } | null> {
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
  const replace = await typed(invoke<boolean>('note_pdf_destination_exists', { path }));
  return { path, replace };
}
