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
export { onVaultCommandFailed } from './tauri/vaultCommands';
export type { SaveTextFileRequest } from './tauri/saveTextFile';
export { saveTextFile } from './tauri/saveTextFile';
export type { ExportPdfRequest, PdfExportReason, PrintedLink, PrintReady } from './tauri/exportPdf';
export { exportPdf, PdfExportError } from './tauri/exportPdf';
export * from './tauri/hostedSync';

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
