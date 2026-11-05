import { isTauri } from '$lib/platform';
import type { PendingUpdate } from '$lib/platform/tauri/updater';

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
export async function checkForUpdate(timeoutMs = 30_000): Promise<PendingUpdate | null> {
  if (!updaterSupported()) return null;
  if (import.meta.env.DEV) {
    const { fakeVersion, makeFakeUpdate } = await import('./updater.fake');
    const v = fakeVersion();
    if (v) return makeFakeUpdate(v);
  }
  const { checkAppUpdate } = await import('$lib/platform/tauri/updater');
  return checkAppUpdate(timeoutMs);
}

/**
 * Downloads, installs and restarts, all in Rust, which saves the open note
 * before the process ends. Resolving means the restart is under way.
 */
export async function installUpdate(
  onProgress?: (received: number, total: number | null) => void,
  onDownloadComplete?: () => void,
): Promise<void> {
  if (import.meta.env.DEV) {
    const { fakeVersion, simulateInstall } = await import('./updater.fake');
    if (fakeVersion()) return simulateInstall(onProgress, onDownloadComplete);
  }

  let received = 0;
  let total: number | null = null;
  const { installAppUpdate } = await import('$lib/platform/tauri/updater');
  await installAppUpdate((event) => {
    switch (event.event) {
      case 'Started':
        total = event.data.contentLength ?? null;
        received = 0;
        onProgress?.(received, total);
        break;
      case 'Progress':
        received += event.data.chunkLength;
        onProgress?.(received, total);
        break;
      case 'Finished':
        onProgress?.(total ?? received, total);
        onDownloadComplete?.();
        break;
    }
  });
}
