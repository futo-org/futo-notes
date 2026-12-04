import { flushCrashQueue, setAppVersion } from './crashHandler';
import {
  discardAllPendingReports,
  getLastSendError,
  loadPendingReports,
  sendPendingReports,
  type PendingCrashReport,
} from './crashReporter';
import { getCachedPreferences, savePreferences } from '$shared/state/appState';
import { getPlatformFS, hasFileSystem } from '$lib/platform';
import type { ToastMessage } from '$shared/notifications/toastBus.svelte';

interface CrashDialogResult {
  action: 'send' | 'discard';
  alwaysSend: boolean;
  userDescription?: string;
}

export function createCrashReporting(showToast: (message: ToastMessage) => void) {
  let pending = $state.raw<PendingCrashReport[]>([]);
  const reports = $derived(pending.map(({ report }) => report));
  let dialogOpen = $state(false);

  async function loadAppVersion(): Promise<void> {
    if (!hasFileSystem) {
      setAppVersion('0.0.0-web');
      return;
    }

    try {
      const platform = await getPlatformFS();
      setAppVersion(await platform.getAppVersion());
    } catch {
      setAppVersion('0.0.0-web');
    }
  }

  async function initialize(): Promise<void> {
    await loadAppVersion();
    await flushCrashQueue();

    if (import.meta.env.DEV) {
      await discardAllPendingReports().catch(() => undefined);
      return;
    }

    if (!getCachedPreferences().crashReporting.enabled) return;

    const pendingReports = await loadPendingReports();
    if (pendingReports.length === 0) return;

    // Scrubbing each report takes a while and Settings is usable meanwhile:
    // decide on what the user chose last, not on what they had at launch.
    const { enabled, alwaysSend } = getCachedPreferences().crashReporting;
    if (!enabled) return;

    if (!alwaysSend) {
      pending = pendingReports;
      dialogOpen = true;
      (document.activeElement as HTMLElement | null)?.blur();
      return;
    }

    const result = await sendPendingReports(pendingReports);
    if (result.sent > 0) {
      showToast({ path: 'crashReporting.sentCount', arguments: { count: result.sent } });
    } else if (result.failed > 0) {
      console.warn('Automatic crash report send failed:', getLastSendError());
      showToast({ path: 'crashReporting.sendFailed' });
    }
  }

  // Fired un-awaited by the dialog, so nothing here may reject: a vault the app
  // cannot write to (crash #1788) would report a fresh crash.
  async function resolve(result: CrashDialogResult): Promise<void> {
    dialogOpen = false;

    if (result.action === 'discard') {
      pending = [];
      const preferences = getCachedPreferences();
      preferences.crashReporting.enabled = false;
      if (!(await savePreferences(preferences))) {
        // The reports stay, so the next launch asks again.
        showToast({ path: 'settings.saveFailed' });
        return;
      }
      // Reporting is off now, so leftover reports are never offered again.
      await discardAllPendingReports().catch((error) =>
        console.warn('Failed to discard pending crash reports:', error),
      );
      showToast({ path: 'crashReporting.disabled' });
      return;
    }

    if (result.alwaysSend) {
      const preferences = getCachedPreferences();
      preferences.crashReporting.alwaysSend = true;
      // The user asked to send; an unsaved "always" only means the dialog asks again.
      await savePreferences(preferences);
    }

    const sendResult = await sendPendingReports(pending, result.userDescription);
    if (sendResult.sent > 0) {
      showToast({ path: 'crashReporting.sentCount', arguments: { count: sendResult.sent } });
    } else if (sendResult.failed > 0) {
      console.warn('Crash report send failed:', getLastSendError());
      showToast({ path: 'crashReporting.sendFailed' });
    }
    pending = [];
  }

  return {
    get reports() {
      return reports;
    },
    get dialogOpen() {
      return dialogOpen;
    },
    initialize,
    resolve,
  };
}
