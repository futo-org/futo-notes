import { Channel } from '@tauri-apps/api/core';

import { invoke } from './invoke';

/** Desktop self-update (apps/tauri/src-tauri/src/updater_commands.rs). */
export interface PendingUpdate {
  version: string;
  currentVersion: string;
  notes?: string;
}

export type InstallProgress =
  { event: 'downloading'; received: number; total: number | null } | { event: 'downloaded' };

export function readSelfUpdateSupported(): Promise<boolean> {
  return invoke<boolean>('app_self_update_supported');
}

/** Rust keeps what it found; `installAppUpdate` applies that. */
export function checkAppUpdate(): Promise<PendingUpdate | null> {
  return invoke<PendingUpdate | null>('app_update_check');
}

/** Whether Rust is installing an update; true for a page reloaded during one. */
export function readAppUpdateInstalling(): Promise<boolean> {
  return invoke<boolean>('app_update_installing');
}

/**
 * Downloads, verifies and installs the checked update, then restarts the app.
 * Rust refuses unless the update it holds is `version`, the one the page showed.
 * It saves the open note before the process ends, so resolving means the app
 * is on its way out.
 */
export function installAppUpdate(
  version: string,
  onProgress: (event: InstallProgress) => void,
): Promise<void> {
  const channel = new Channel<InstallProgress>();
  channel.onmessage = onProgress;
  return invoke<void>('app_update_install', { version, onProgress: channel });
}
