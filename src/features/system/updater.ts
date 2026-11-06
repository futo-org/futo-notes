import { isTauri } from '$lib/platform';
import type { PendingUpdate } from '$lib/platform/tauri/updater';
import { flushPendingSaveBeforeExit } from '$shared/lifecycle/flushBeforeExit';

export type { PendingUpdate };

export function updaterSupported(): boolean {
  return isTauri;
}

export async function selfUpdateSupported(): Promise<boolean> {
  if (!updaterSupported()) return false;
  if (import.meta.env.DEV) {
    const { fakeVersion } = await import('./updater.fake');
    if (fakeVersion()) return true;
  }
  try {
    const { readSelfUpdateSupported } = await import('$lib/platform/tauri/updater');
    return await readSelfUpdateSupported();
  } catch {
    return false;
  }
}

export async function relaunchApp(): Promise<void> {
  if (import.meta.env.DEV) {
    const { fakeVersion } = await import('./updater.fake');
    if (fakeVersion()) return;
  }
  const { relaunchApp: relaunch } = await import('$lib/platform/tauri/updater');
  await relaunch();
}

/** Rust keeps the update it finds; `installUpdate` applies that one. */
export async function checkForUpdate(): Promise<PendingUpdate | null> {
  if (!updaterSupported()) return null;
  if (import.meta.env.DEV) {
    const { fakeVersion, makeFakeUpdate } = await import('./updater.fake');
    const v = fakeVersion();
    if (v) return makeFakeUpdate(v);
  }
  const { checkAppUpdate } = await import('$lib/platform/tauri/updater');
  return checkAppUpdate();
}

/**
 * Saves the pending title rename, then downloads, installs and restarts, all in
 * Rust, which saves the open note's body before the process ends. The caller
 * makes the title read-only first, so nothing arrives after the drain. Resolving
 * means the restart is under way.
 */
export async function installUpdate(
  onProgress?: (received: number, total: number | null) => void,
  onDownloadComplete?: () => void,
): Promise<void> {
  // Only the page holds a title rename; Rust cannot save it on the way out.
  await flushPendingSaveBeforeExit();
  if (import.meta.env.DEV) {
    const { fakeVersion, simulateInstall } = await import('./updater.fake');
    if (fakeVersion()) return simulateInstall(onProgress, onDownloadComplete);
  }

  const { installAppUpdate } = await import('$lib/platform/tauri/updater');
  await installAppUpdate((event) =>
    event.event === 'downloading'
      ? onProgress?.(event.received, event.total)
      : onDownloadComplete?.(),
  );
}
