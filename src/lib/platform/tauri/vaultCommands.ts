import type { InvokeArgs, InvokeOptions } from '@tauri-apps/api/core';

import { invoke } from './invoke';

let vaultCommandFailed: () => void = () => {};

/** Every vault command that fails reports here — the only sign that a vault which
 *  still reads refuses writes, or that one went missing mid-session. */
export function onVaultCommandFailed(listener: () => void): void {
  vaultCommandFailed = listener;
}

/** A command that reads or writes the vault: notes, app data, images. */
export function invokeVaultCommand<T>(
  command: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
): Promise<T> {
  return invoke<T>(command, args, options).catch((error: unknown) => {
    vaultCommandFailed();
    throw error;
  });
}

/** How a command that resolves the vault root (`local_notes_snapshot`, the other note
 *  and app-data commands) fails once a custom vault folder is gone: Rust
 *  `vault_location::VAULT_UNAVAILABLE`, kept equal by tests/conformance/constants.json.
 *  They return a plain string, so the opening is the only marker. */
export const VAULT_UNAVAILABLE_OPENING = "Can't find your vault folder at";

/** How `notes_dir_override_save` refuses a folder that is, or is inside, the app's
 *  own data folder (where the sync secrets file lives): Rust
 *  `vault_location/app_data_refusal.rs` `APP_DATA_FOLDER_REFUSED`, kept equal by
 *  tests/conformance/constants.json. */
export const APP_DATA_FOLDER_REFUSED_OPENING = 'FUTO Notes keeps its own data in';

/** How a folder the other kind of build owns is refused, at pick and at launch (a dev
 *  build on a production install's folder, or the reverse): Rust `vault_location`
 *  `FOLDER_OWNER_REFUSED`, kept equal by tests/conformance/constants.json. */
export const FOLDER_OWNER_REFUSED_OPENING = "FUTO Notes won't open that folder";

/** Sync stopped itself on a folder another kind of build owns (the engine asks
 *  before every cycle): the vault status says so too, so the unusable-vault banner
 *  and the edit lock follow, exactly as for a failed note command. Any other
 *  failure is not the folder's and is left alone. */
export function reportFolderOwnerRefusal(error: unknown): void {
  if (isFolderOwnerRefusal(error)) vaultCommandFailed();
}

/** A picked vault folder was refused because another kind of build owns it. */
export function isFolderOwnerRefusal(error: unknown): boolean {
  const message = error instanceof Error ? error.message : error;
  return typeof message === 'string' && message.startsWith(FOLDER_OWNER_REFUSED_OPENING);
}

/** A picked vault folder was refused for being the app's own data folder. */
export function isAppDataFolderRefusal(error: unknown): boolean {
  const message = error instanceof Error ? error.message : error;
  return typeof message === 'string' && message.startsWith(APP_DATA_FOLDER_REFUSED_OPENING);
}

/** The vault folder is gone: an expected state the unusable-vault banner reports,
 *  not a bug. Decided from the failure itself, never from the cached vault status,
 *  which is re-read asynchronously after the failure. */
export function isVaultUnavailableError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : error;
  return typeof message === 'string' && message.startsWith(VAULT_UNAVAILABLE_OPENING);
}
