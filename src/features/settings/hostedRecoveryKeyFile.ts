import { saveTextFile } from '$lib/platform/tauri';
import { localizedText } from '$shared/localization';

/** The file a person saves their recovery key into. */
const RECOVERY_KEY_FILENAME = 'futo-notes-recovery-key.txt';

/**
 * Saves the recovery key through the save dialog, or to `path` (the agent's
 * `SaveRecoveryKey`), answering whether a file was written. The key alone, so
 * the saved file pastes straight back into the unlock field. The filename
 * carries the explanation instead.
 */
export async function saveRecoveryKeyFile(key: string, path?: string): Promise<boolean> {
  return saveTextFile({
    suggestedName: RECOVERY_KEY_FILENAME,
    filterName: localizedText('sync.hosted.recoveryKey.fileFilterName'),
    extensions: ['txt'],
    contents: `${key}\n`,
    ...(path === undefined ? {} : { path }),
  });
}
