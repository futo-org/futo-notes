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
   * The note the export began on is still the one the window shows. Asked before printing
   * (false: nothing is written) and after (false: the PDF just written is removed), so no
   * PDF pairs one note's title with another note's body.
   */
  stillOpen: () => boolean;
}

/** How an export ended: written, canceled in the dialog, given up because the open note
 *  changed while it ran, or printed blank twice (nothing left on disk either way). Anything
 *  else throws. */
export type ExportPdfResult = 'written' | 'canceled' | 'noteChanged' | 'blank';

/** What `export_note_pdf` answers: written, or (Linux) every page came out blank and the file
 *  was removed (apps/tauri/src-tauri/src/pdf_export/blank_print.rs). */
type Printed = 'written' | 'blank';

/** A blank print is printed once more, from a page made ready again, then reported. */
const PRINT_ATTEMPTS = 2;

let lastFolder: string | null = null;

export async function exportPdf(request: ExportPdfRequest): Promise<ExportPdfResult> {
  if (request.path !== undefined) {
    const { exists } = await import('@tauri-apps/plugin-fs');
    if (await exists(request.path)) throw new Error(`${request.path} already exists`);
  }
  const path = request.path ?? (await pickPath(request));
  if (typeof path !== 'string') return 'canceled';
  const { dirname } = await import('@tauri-apps/api/path');
  lastFolder = await dirname(path);
  let ready: PrintReady | null = await request.prepare();
  // Every engine names its PDF after the page's title: for the print, the note's.
  const windowTitle = document.title;
  try {
    for (let attempt = 1; ; attempt++) {
      if (!request.stillOpen()) return 'noteChanged';
      document.title = request.title;
      const printed = await invoke<Printed>('export_note_pdf', {
        path,
        title: request.title,
        links: ready.links,
      });
      document.title = windowTitle;
      if (printed !== 'blank') break;
      if (attempt === PRINT_ATTEMPTS) return 'blank';
      const used: PrintReady = ready;
      ready = null;
      used.restore();
      ready = await request.prepare();
    }
  } finally {
    document.title = windowTitle;
    ready?.restore();
  }
  if (!request.stillOpen()) {
    const { remove } = await import('@tauri-apps/plugin-fs');
    await remove(path);
    return 'noteChanged';
  }
  return 'written';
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
