// TS side of the cross-language constants gate (architecture-hardening.md
// PKT-7 gate 3 / findings F7, F21). Reads the SAME
// tests/conformance/constants.json the Rust side is pinned to
// (crates/futo-notes-model/tests/conformance.rs's `constants_conformance`,
// apps/tauri/src-tauri/src/filesystem_watcher.rs's suppression-window test,
// apps/tauri/src-tauri/src/vault_location.rs's vault-unavailable opening test,
// apps/tauri/src-tauri/src/vault_location/app_data_refusal.rs's refusal opening test)
// and asserts the TS copies agree. A copy drifting in either language fails
// here or there.

import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

import { MAX_TITLE_LENGTH } from '$lib/rules';
import { SYNC_WRITE_TTL_MS } from '$lib/platform/writeSuppression';
import {
  APP_DATA_FOLDER_REFUSED_OPENING,
  FOLDER_OWNER_REFUSED_OPENING,
  VAULT_UNAVAILABLE_OPENING,
} from '$lib/platform/tauri/vaultCommands';

const CONSTANTS_PATH = join(
  dirname(fileURLToPath(import.meta.url)),
  '../../tests/conformance/constants.json',
);

const constants = JSON.parse(readFileSync(CONSTANTS_PATH, 'utf8'));

describe('cross-language constants conformance', () => {
  it('rules MAX_TITLE_LENGTH matches the fixture', () => {
    expect(MAX_TITLE_LENGTH).toBe(constants.maxTitleLength);
  });

  it('writeSuppression TTL matches the fixture and Rust watcher window', () => {
    expect(SYNC_WRITE_TTL_MS).toBe(constants.writeSuppressionSyncTtlMs);
    expect(SYNC_WRITE_TTL_MS).toBe(constants.watcherSuppressionWindowMs);
  });

  it('the vault-unavailable error opening matches the fixture and Rust vault_location', () => {
    expect(VAULT_UNAVAILABLE_OPENING).toBe(constants.vaultUnavailableMessageOpening);
  });

  it('the app-data-folder refusal opening matches the fixture and Rust vault_location', () => {
    expect(APP_DATA_FOLDER_REFUSED_OPENING).toBe(constants.appDataFolderRefusedOpening);
  });

  it('the folder-owner refusal opening matches the fixture and Rust vault_location', () => {
    expect(FOLDER_OWNER_REFUSED_OPENING).toBe(constants.folderOwnerRefusedOpening);
  });
});
