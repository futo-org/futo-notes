import { createTauriAdapter } from './tauri/adapter';
import { createAppConfigStore } from './tauri/appConfig';

export type { AppConfig, AppConfigUpdates, PersistedTab, PersistedTabs } from './tauri/appConfig';
export { reportUnsavedEdits } from './tauri/closeDeadline';
export type { VaultStatus } from './tauri/notesRoot';
export {
  vaultDisplayPath,
  vaultStatus,
  resolveDefaultNotesRoot,
  puppetNotesDirRefusal,
} from './tauri/notesRoot';
export {
  isAppDataFolderRefusal,
  isFolderOwnerRefusal,
  onVaultCommandFailed,
} from './tauri/vaultCommands';
export type { SaveTextFileRequest } from './tauri/saveTextFile';
export { saveTextFile } from './tauri/saveTextFile';
export { relaunchDesktopApp } from './tauri/relaunchDesktopApp';
export * from './tauri/hostedSync';
export * from './tauri/agentPairing';

const adapter = createTauriAdapter();

export const tauriFS = adapter.fs;
export const onFileChange = adapter.onFileChange;
export const sweepStaleTemps = adapter.sweepStaleTemps;

const appConfig = createAppConfigStore({
  storage: tauriFS,
  invalidateNotesRoot: adapter.invalidateNotesRoot,
});

export const getConfig = appConfig.getConfig;
export const saveConfig = appConfig.saveConfig;
export const loadOpenFoldersConfig = appConfig.loadOpenFoldersConfig;
export const setNotesDir = appConfig.setNotesDir;
export const flushAppConfigWrites = appConfig.flushWrites;
