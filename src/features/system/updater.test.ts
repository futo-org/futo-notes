import { describe, it, expect, vi, beforeEach } from 'vitest';

const invokeMock = vi.fn();
const relaunchMock = vi.fn();

vi.mock('$lib/platform', () => ({ isTauri: true }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
  Channel: class {
    onmessage: (message: unknown) => void = () => {};
  },
}));
vi.mock('@tauri-apps/plugin-process', () => ({ relaunch: relaunchMock }));
const drainMock = vi.fn(async () => {});
vi.mock('$shared/lifecycle/flushBeforeExit', () => ({
  flushPendingSaveBeforeExit: () => drainMock(),
}));

import { checkForUpdate, installUpdate, relaunchApp, selfUpdateSupported } from './updater';

/** Answers `app_update_install` by sending `events` down the channel it was given. */
function installSends(events: unknown[]): void {
  invokeMock.mockImplementation(
    async (command: string, args: { onProgress: { onmessage: (e: unknown) => void } }) => {
      if (command !== 'app_update_install') throw new Error(`unexpected ${command}`);
      for (const event of events) args.onProgress.onmessage(event);
    },
  );
}

beforeEach(() => {
  invokeMock.mockReset();
  relaunchMock.mockReset();
  drainMock.mockClear();
  vi.unstubAllEnvs();
});

describe('fake update mode (dev VITE_FAKE_UPDATE)', () => {
  it('selfUpdateSupported short-circuits true (a dev build reports unsupported otherwise)', async () => {
    vi.stubEnv('VITE_FAKE_UPDATE', '2.0.0');
    expect(await selfUpdateSupported()).toBe(true);
  });

  it('checkForUpdate returns a synthetic update without asking Rust', async () => {
    vi.stubEnv('VITE_FAKE_UPDATE', '2.0.0');
    const u = await checkForUpdate();
    expect(u?.version).toBe('2.0.0');
    expect(u?.currentVersion).toBe('0.1.0');
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('installUpdate simulates progress to 100, then the restart, never installs', async () => {
    vi.stubEnv('VITE_FAKE_UPDATE', '2.0.0');
    const reload = vi.fn();
    vi.stubGlobal('location', { reload });
    vi.useFakeTimers();
    const progress: Array<[number, number | null]> = [];
    const done = vi.fn();
    const p = installUpdate((received, total) => progress.push([received, total]), done);
    await vi.advanceTimersByTimeAsync(200 * 6 + 50);
    await p;
    expect(progress.at(-1)).toEqual([100, 100]);
    expect(done).toHaveBeenCalledOnce();
    expect(reload).toHaveBeenCalledOnce();
    expect(invokeMock).not.toHaveBeenCalled();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('relaunchApp is a no-op (does not kill the dev app)', async () => {
    vi.stubEnv('VITE_FAKE_UPDATE', '2.0.0');
    await relaunchApp();
    expect(relaunchMock).not.toHaveBeenCalled();
  });

  it('with fake off, checkForUpdate asks Rust', async () => {
    invokeMock.mockResolvedValue(null);
    expect(await checkForUpdate()).toBeNull();
    expect(invokeMock).toHaveBeenCalledWith('app_update_check');
  });
});

describe('checkForUpdate', () => {
  it("returns Rust's summary of the update it found", async () => {
    invokeMock.mockResolvedValue({ version: '1.6.0', currentVersion: '1.5.4', notes: 'Bug fixes' });
    expect(await checkForUpdate()).toEqual({
      version: '1.6.0',
      currentVersion: '1.5.4',
      notes: 'Bug fixes',
    });
  });

  it('propagates endpoint/network errors to the caller', async () => {
    invokeMock.mockRejectedValue('network down');
    await expect(checkForUpdate()).rejects.toBe('network down');
  });

  it('returns null without asking Rust when unsupported', async () => {
    vi.resetModules();
    vi.doMock('$lib/platform', () => ({ isTauri: false }));
    const { checkForUpdate: cfu, updaterSupported: us } = await import('./updater');
    expect(us()).toBe(false);
    expect(await cfu()).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();
    vi.doUnmock('$lib/platform');
    vi.resetModules();
  });
});

describe('installUpdate', () => {
  it('passes the download progress through, then signals the download complete', async () => {
    installSends([
      { event: 'downloading', received: 40, total: 100 },
      { event: 'downloading', received: 100, total: 100 },
      { event: 'downloaded' },
    ]);
    const progress: Array<[number, number | null]> = [];
    const onDownloadComplete = vi.fn();
    await installUpdate((received, total) => progress.push([received, total]), onDownloadComplete);
    expect(progress).toEqual([
      [40, 100],
      [100, 100],
    ]);
    expect(onDownloadComplete).toHaveBeenCalledOnce();
  });

  it('leaves the restart to Rust, which saves the open note on the way out', async () => {
    installSends([]);
    await installUpdate();
    expect(invokeMock).toHaveBeenCalledOnce();
    expect(relaunchMock).not.toHaveBeenCalled();
  });

  it('saves the pending title rename before Rust takes over the exit', async () => {
    installSends([]);
    let drained!: () => void;
    drainMock.mockImplementationOnce(() => new Promise<void>((resolve) => (drained = resolve)));
    const install = installUpdate();
    // Long enough for the install's imports to settle and reach Rust if nothing held it.
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(drainMock).toHaveBeenCalledOnce();
    expect(invokeMock).not.toHaveBeenCalled();
    drained();
    await install;
    expect(invokeMock).toHaveBeenCalledOnce();
  });

  it('propagates a failed download or install', async () => {
    invokeMock.mockRejectedValue('signature mismatch');
    await expect(installUpdate()).rejects.toBe('signature mismatch');
  });
});

describe('relaunchApp', () => {
  it('restarts through plugin-process (an event-loop exit, so Rust saves)', async () => {
    await relaunchApp();
    expect(relaunchMock).toHaveBeenCalledOnce();
  });
});
