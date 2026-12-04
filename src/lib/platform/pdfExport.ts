/**
 * "Export to PDF…" as a platform capability (`PlatformFS.exportPdf`): the shapes the note
 * action and a platform's printer share. Only the desktop shell can print a page to a file
 * (src/lib/platform/tauri/exportPdf.ts); elsewhere the capability is absent and the menu
 * does not offer it.
 */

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
