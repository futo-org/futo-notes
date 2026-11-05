import { Channel } from '@tauri-apps/api/core';

import { invoke } from './invoke';

/** Desktop self-update (apps/tauri/src-tauri/src/updater_commands.rs). */
export interface PendingUpdate {
  version: string;
  currentVersion: string;
  notes?: string;
}

export type DownloadEvent =
  | { event: 'Started'; data: { contentLength?: number | null } }
  | { event: 'Progress'; data: { chunkLength: number } }
  | { event: 'Finished' };

export function readSelfUpdateSupported(): Promise<boolean> {
  return invoke<boolean>('app_self_update_supported');
}

/** Rust keeps what it found; `installAppUpdate` applies that. */
export function checkAppUpdate(timeoutMs: number): Promise<PendingUpdate | null> {
  return invoke<PendingUpdate | null>('app_update_check', { timeoutMs });
}

/**
 * Downloads, verifies and installs the checked update, then restarts the app.
 * Rust saves the open note before the process ends, so resolving means the app
 * is on its way out.
 */
export function installAppUpdate(onEvent: (event: DownloadEvent) => void): Promise<void> {
  const channel = new Channel<DownloadEvent>();
  channel.onmessage = onEvent;
  return invoke<void>('app_update_install', { onEvent: channel });
}

/** Restarts through the event loop, so `RunEvent::Exit` saves the open note. */
export async function relaunchApp(): Promise<void> {
  const { relaunch } = await import('@tauri-apps/plugin-process');
  await relaunch();
}
