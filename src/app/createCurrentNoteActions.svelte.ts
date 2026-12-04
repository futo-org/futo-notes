import { recordPuppetCopy } from '$app/puppet/puppetRegistry';
import {
  getPlatformFS,
  isTauri,
  PdfExportError,
  type PdfExportReason,
  type PlatformFS,
  type PrintReady,
} from '$lib/platform';
import { idLeaf, safeNotePath } from '$lib/platform/pathSafety';
import { getConfig } from '$lib/platform/tauri';
import { confirmDialog } from '$shared/dialogs/confirmDialog';
import { noteDeleteIsPermanent } from '$features/notes/deleteConfirmation';
import { pickNoteForAction } from '$features/notes/noteActionTarget';
import { deleteNote as deleteNoteFromVault, moveNote } from '$features/notes/notes.svelte';
import { localizedText } from '$shared/localization';
import type { ToastMessage } from '$shared/notifications/toastBus.svelte';

export interface CurrentNoteActionsDeps {
  getActiveNoteId: () => string | null;
  /** The open note's title as its field shows it: the exported PDF's name and title. */
  getActiveTitle: () => string;
  /** Makes the open note's page whole for printing (every picture loaded or settled).
   *  Answers the web links it prints and what puts the page back once the export is over. */
  prepareForPrint: () => Promise<PrintReady>;
  /** Grows whenever another note is handed to the editor (the session's `noteSwitches`). */
  getNoteSwitches: () => number;
  /** The note the editor shows, settled, and which attachment of it (it grows each time the
   *  editor shows a note); null while a switch is pending or none is shown. */
  getPrintAttachment: () => PrintAttachment | null;
  runWithActiveNoteLock: <T>(operation: () => Promise<T>) => Promise<T>;
  showToast: (message: ToastMessage) => void;
  onDeleted: (id: string) => void;
  onActiveNoteDeleted: () => void;
}

/** The note the editor shows, as `getPrintAttachment` answers it. */
export interface PrintAttachment {
  noteId: string;
  generation: number;
}

/** The catalog's words for each way an export ends without a PDF and without a failure of
 *  the native side. */
const EXPORT_PDF_ENDINGS = {
  blank: 'notes.errors.exportPdfBlank',
  noteChanged: 'notes.errors.exportPdfNoteChanged',
  busy: 'notes.errors.exportPdfBusy',
} as const;

/** The catalog's words for each native failure reason. */
const PDF_FAILURE_MESSAGES: Record<PdfExportReason, string> = {
  invalidPath: 'notes.errors.exportPdfInvalidPath',
  exists: 'notes.errors.exportPdfExists',
  busy: 'notes.errors.exportPdfBusy',
  webviewTooOld: 'notes.errors.exportPdfWebviewTooOld',
  printFailed: 'notes.errors.exportPdfPrintFailed',
  writeFailed: 'notes.errors.exportPdfWriteFailed',
  timeout: 'notes.errors.exportPdfTimeout',
  invalidOutput: 'notes.errors.exportPdfInvalidOutput',
};

/** Why an export failed, in the person's language; the OS's own words follow when it gave
 *  any. */
function pdfFailureReason(cause: unknown): string {
  if (!(cause instanceof PdfExportError)) {
    return localizedText('notes.errors.exportPdfUnexpected');
  }
  const reason = localizedText(PDF_FAILURE_MESSAGES[cause.reason]);
  return cause.detail
    ? localizedText('notes.errors.exportPdfReasonDetail', { reason, detail: cause.detail })
    : reason;
}

/** How an export ended: written, canceled in the dialog, or failed for `reason`. */
export type PdfExportOutcome =
  { kind: 'written' } | { kind: 'canceled' } | { kind: 'failed'; reason: string };

// Open-note overflow menu (list.md): Copy file path, Export to PDF (desktop), Move to folder,
// Delete note.
// Neither move nor delete predicts the open note's identity: the store moves the
// editor's attachment and the session follows the editor; a delete closes it.
export function createCurrentNoteActions(deps: CurrentNoteActionsDeps) {
  let menuOpen = $state(false);
  let movePickerOpen = $state(false);
  /** The platform's PDF printer, once the platform is known; absent where it has none. */
  let exportPdf = $state<PlatformFS['exportPdf']>();
  void getPlatformFS().then((fs) => {
    exportPdf = fs.exportPdf;
  });

  function closeMenu(): void {
    menuOpen = false;
  }

  async function copyFilePath(): Promise<void> {
    closeMenu();
    const id = deps.getActiveNoteId();
    if (!id) return;
    try {
      const text = isTauri ? safeNotePath((await getConfig()).notesDir, id) : `${id}.md`;
      if (isTauri) {
        await (await getPlatformFS()).writeClipboardText(text);
      } else {
        await navigator.clipboard?.writeText(text);
      }
      recordPuppetCopy(text);
      deps.showToast({ path: 'notes.pathCopied' });
    } catch (error) {
      console.warn('Failed to copy file path:', error);
    }
  }

  /** Desktop: the open note as it shows, printed to a PDF where the person picks (or at
   *  `path`, the agent's `ExportNoteToPdf`). The draft on screen is what prints: nothing is
   *  saved or read back first. Another note opened while it runs, even one switched away from
   *  and back, fails the export and leaves no PDF: the title is the one it began with. It
   *  starts only from a settled editor showing the note the title belongs to. */
  async function exportToPdf(path?: string): Promise<PdfExportOutcome> {
    closeMenu();
    const id = deps.getActiveNoteId();
    const title = deps.getActiveTitle() || (id ? idLeaf(id) : '');
    const switches = deps.getNoteSwitches();
    const attachment = deps.getPrintAttachment();
    const print = (await getPlatformFS()).exportPdf;
    let reason: string;
    if (!print) {
      reason = localizedText('notes.errors.exportPdfUnexpected');
    } else if (id === null || attachment === null || attachment.noteId !== id) {
      reason = localizedText('notes.errors.exportPdfNotReady');
    } else {
      try {
        const result = await print({
          suggestedName: `${title}.pdf`,
          filterName: localizedText('notes.pdfFileFilterName'),
          title,
          prepare: deps.prepareForPrint,
          stillOpen: () =>
            deps.getNoteSwitches() === switches &&
            deps.getPrintAttachment()?.generation === attachment.generation,
          ...(path === undefined ? {} : { path }),
        });
        if (result === 'canceled') return { kind: 'canceled' };
        if (result === 'written') {
          deps.showToast({ path: 'notes.exportedToPdf' });
          return { kind: 'written' };
        }
        reason = localizedText(EXPORT_PDF_ENDINGS[result]);
      } catch (cause) {
        reason = pdfFailureReason(cause);
        console.warn('Failed to export the note to PDF', cause);
      }
    }
    deps.showToast({ path: 'notes.errors.exportPdfFailed', arguments: { detail: reason } });
    return { kind: 'failed', reason };
  }

  function openMovePicker(): void {
    closeMenu();
    movePickerOpen = true;
  }

  function closeMovePicker(): void {
    movePickerOpen = false;
  }

  async function moveToFolder(folderPath: string): Promise<void> {
    movePickerOpen = false;
    const pick = pickNoteForAction(deps.getActiveNoteId());
    await deps.runWithActiveNoteLock(async () => {
      const fromId = pick.resolve();
      if (!fromId) return deps.showToast({ path: 'notes.unavailable' });
      const leaf = idLeaf(fromId);
      const wantedId = folderPath ? `${folderPath}/${leaf}` : leaf;
      if (wantedId === fromId) return;
      try {
        await moveNote(fromId, wantedId);
        deps.showToast(
          folderPath
            ? { path: 'notes.movedTo', arguments: { destination: folderPath } }
            : { path: 'notes.movedToNotes' },
        );
      } catch (cause) {
        console.warn('Failed to move current note', cause);
        deps.showToast({ path: 'notes.errors.moveFailed' });
      }
    });
  }

  async function deleteCurrentNote(): Promise<void> {
    closeMenu();
    const pick = pickNoteForAction(deps.getActiveNoteId());
    const confirmation = (await noteDeleteIsPermanent())
      ? localizedText('notes.delete.thisNotePermanentConfirmation')
      : localizedText('notes.delete.thisNoteRecoverableConfirmation');
    const confirmed = await confirmDialog(confirmation, {
      title: localizedText('notes.delete.heading'),
      kind: 'warning',
    });
    if (!confirmed) return;
    await deps.runWithActiveNoteLock(async () => {
      const id = pick.resolve();
      if (!id) return deps.showToast({ path: 'notes.unavailable' });
      try {
        await deleteNoteFromVault(id);
        if (deps.getActiveNoteId() === id) deps.onActiveNoteDeleted();
        deps.onDeleted(id);
        deps.showToast({ path: 'notes.deleted' });
      } catch (cause) {
        console.warn('Failed to delete current note', cause);
        deps.showToast({ path: 'notes.errors.deleteFailed' });
      }
    });
  }

  return {
    get menuOpen() {
      return menuOpen;
    },
    get movePickerOpen() {
      return movePickerOpen;
    },
    toggleMenu(): void {
      menuOpen = !menuOpen;
    },
    closeMenu,
    copyFilePath,
    /** Only a platform that can print a page to a file (the desktop shell) offers it. */
    get canExportPdf() {
      return exportPdf !== undefined;
    },
    exportToPdf,
    openMovePicker,
    closeMovePicker,
    moveToFolder,
    deleteCurrentNote,
  };
}
