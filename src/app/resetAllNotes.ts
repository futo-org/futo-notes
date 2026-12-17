import { deleteAllNotes } from '$features/notes/notes.svelte';

// M4: the destructive reset ordering (owner check → pause → drain → disconnect +
// drop stored password → wipe) lives in deleteAllNotes. The shell owns only the reload,
// which clears the module-level singletons deleteAllNotes deliberately does not
// touch (initialized flags, tabs, watcher/notes-root caches) so the next launch
// starts LOCAL from a clean slate.
export async function resetAllNotes(): Promise<void> {
  await deleteAllNotes();
  reloadAfterFullReset();
}

/** Restarts the app on what a Full reset left, finished or failed partway.
 * The URL names the open note (`#/note/<id>`), and the reloaded shell opens it
 * unchecked, which writes a removed note back as an empty one. */
export function reloadAfterFullReset(): void {
  window.history.replaceState(null, '', window.location.pathname + window.location.search);
  window.location.reload();
}
