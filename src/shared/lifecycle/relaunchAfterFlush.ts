import { relaunchDesktopApp } from '$lib/platform/tauri';
import { flushPendingSaveBeforeExit } from './flushBeforeExit';

/** Every relaunch drains the open note's pending save first: a relaunch ends the process without a CloseRequested. */
export async function relaunchAfterFlush(): Promise<void> {
  await flushPendingSaveBeforeExit();
  await relaunchDesktopApp();
}
