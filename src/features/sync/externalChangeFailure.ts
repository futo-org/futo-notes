import { isEditorSaveFailure } from '$lib/platform/tauri/editorHost';
import { isVaultUnavailableError } from '$lib/platform/tauri/vaultCommands';
import { reportCaughtError } from '$features/system/crashHandler';

/**
 * A failure in work that runs off the file watcher or a detached timer, where nothing
 * awaits it. The vault folder going missing while the app runs (crash #1845) is
 * expected: the failed vault command has already raised the unusable-vault banner, so
 * it is only logged. So is a failed save of the open note (crash #1882, a read macOS
 * canceled): the editor's host retries it and reports a lasting failure itself. Anything
 * else is a bug and is still filed as a crash.
 */
export function reportExternalChangeFailure(error: unknown): void {
  if (isVaultUnavailableError(error) || isEditorSaveFailure(error)) {
    console.warn('External change handling failed:', error);
    return;
  }
  console.error('External change handling failed:', error);
  reportCaughtError(error);
}
