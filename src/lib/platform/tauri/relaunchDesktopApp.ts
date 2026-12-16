import { invoke } from './invoke';

/** Ends the app and starts it again (app_relaunch.rs). */
export async function relaunchDesktopApp(): Promise<void> {
  await invoke<void>('relaunch_app');
}
