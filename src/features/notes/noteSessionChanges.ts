import { idParent } from '$lib/platform/pathSafety';
import { collisionKey, FALLBACK_TITLE, sanitizeFilename } from '$lib/rules';
import type { NotePreview } from '$shared/types/note';

export function normalizeTitleForPersistence(title: string): string {
  return title.trim() || FALLBACK_TITLE;
}

/** Whether `title` holds an edit `savedTitle` lacks; whitespace a save trims is not one. */
export function titleHasUnsavedEdit(title: string, savedTitle: string): boolean {
  // A name of only spaces (` .md`) is kept as it is, so any typed title edits it, even the
  // fallback's own name: comparing both through the fallback would call them equal.
  if (savedTitle.trim() === '') return title.trim() !== '';
  return normalizeTitleForPersistence(title) !== normalizeTitleForPersistence(savedTitle);
}

export function editorHasUnseenChanges(params: {
  editorContent: string | undefined;
  savedContent: string;
  title: string;
  savedTitle: string;
}): boolean {
  if (params.editorContent === undefined) return false;
  return (
    params.editorContent !== params.savedContent ||
    titleHasUnsavedEdit(params.title, params.savedTitle)
  );
}

/* Ids compared as the file system and the store's `collision_key` do: a case
 * or Unicode-normalization variant names the same file on macOS and Windows.
 * The title field checks every keystroke against the whole vault, so each note's
 * key is computed once and remembered. */
const fileKeys = new Map<string, string>();
function fileKey(id: string): string {
  let key = fileKeys.get(id);
  if (key === undefined) {
    key = collisionKey(id);
    fileKeys.set(id, key);
  }
  return key;
}

export function hasDuplicateNoteTitle(
  checkTitle: string,
  notes: NotePreview[],
  originalId: string | null,
  pendingFolder: string | null,
): boolean {
  const leaf = sanitizeFilename(normalizeTitleForPersistence(checkTitle));
  const parentFolder = originalId ? idParent(originalId) : (pendingFolder ?? '');
  const checkId = parentFolder ? `${parentFolder}/${leaf}` : leaf;
  const checkKey = collisionKey(checkId);
  // Forget ids that left the vault, never the ones this scan is about to reuse.
  if (fileKeys.size > 2 * notes.length + 1000) fileKeys.clear();
  return notes.some((note) => fileKey(note.id) === checkKey && note.id !== originalId);
}
