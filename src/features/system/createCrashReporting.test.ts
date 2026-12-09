import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const savePreferences = vi.fn();
const stored = vi.hoisted(() => ({ enabled: true, alwaysSend: false }));
vi.mock('$shared/state/appState', () => ({
  getCachedPreferences: () => ({
    crashReporting: { enabled: stored.enabled, alwaysSend: stored.alwaysSend },
  }),
  savePreferences: (...args: unknown[]) => savePreferences(...args),
}));

const sendPendingReports = vi.fn();
const discardAllPendingReports = vi.fn();
const loadPendingReports = vi.fn();
vi.mock('./crashReporter', () => ({
  discardAllPendingReports: () => discardAllPendingReports(),
  getLastSendError: () => null,
  loadPendingReports: () => loadPendingReports(),
  sendPendingReports: (...args: unknown[]) => sendPendingReports(...args),
}));

vi.mock('./crashHandler', () => ({ flushCrashQueue: vi.fn(), setAppVersion: vi.fn() }));
vi.mock('$lib/platform', () => ({ getPlatformFS: vi.fn(), hasFileSystem: false }));

import { createCrashReporting } from './createCrashReporting.svelte';

// Crash #1788: the dialog fires `resolve` un-awaited, so a vault the app cannot
// write to must end in a message, never a rejection.
describe('createCrashReporting.resolve when the preference cannot be saved', () => {
  const denied = new Error('Permission denied (os error 13)');
  const showToast = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    savePreferences.mockResolvedValue(false);
    sendPendingReports.mockResolvedValue({ sent: 1, failed: 0 });
    discardAllPendingReports.mockResolvedValue(undefined);
  });

  it('still sends the reports the user chose to send', async () => {
    await createCrashReporting(showToast).resolve({ action: 'send', alwaysSend: true });

    expect(sendPendingReports).toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledWith({
      path: 'crashReporting.sentCount',
      arguments: { count: 1 },
    });
  });

  it('says the choice was not saved', async () => {
    await createCrashReporting(showToast).resolve({ action: 'discard', alwaysSend: false });

    expect(showToast).toHaveBeenCalledWith({ path: 'settings.saveFailed' });
    expect(showToast).not.toHaveBeenCalledWith({ path: 'crashReporting.disabled' });
  });

  // Reporting is off once the preference saved, so leftover reports are never
  // offered again — failing to delete them is not worth an error.
  it('does not reject when the pending reports cannot be deleted', async () => {
    savePreferences.mockResolvedValue(true);
    discardAllPendingReports.mockRejectedValue(denied);

    await createCrashReporting(showToast).resolve({ action: 'discard', alwaysSend: false });

    expect(showToast).toHaveBeenCalledWith({ path: 'crashReporting.disabled' });
  });
});

describe('createCrashReporting.initialize', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubEnv('DEV', false);
    vi.stubGlobal('document', { activeElement: null });
    stored.enabled = true;
    stored.alwaysSend = true;
    sendPendingReports.mockResolvedValue({ sent: 1, failed: 0 });
  });

  afterEach(() => {
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
  });

  // Reading the reports scrubs each against the vault, which takes a while;
  // Settings is usable meanwhile.
  it('sends nothing when reporting is turned off while the reports load', async () => {
    loadPendingReports.mockImplementation(async () => {
      stored.enabled = false;
      return [{ filename: 'crash-1.json', report: { error: 'boom' } }];
    });

    await createCrashReporting(vi.fn()).initialize();

    expect(sendPendingReports).not.toHaveBeenCalled();
  });

  it('asks instead of sending when Always send is turned off while the reports load', async () => {
    loadPendingReports.mockImplementation(async () => {
      stored.alwaysSend = false;
      return [{ filename: 'crash-1.json', report: { error: 'boom' } }];
    });
    const crashReporting = createCrashReporting(vi.fn());

    await crashReporting.initialize();

    expect(sendPendingReports).not.toHaveBeenCalled();
    expect(crashReporting.dialogOpen).toBe(true);
  });
});
