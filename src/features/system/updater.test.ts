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

import { checkForUpdate, installUpdate, relaunchApp, selfUpdateSupported } from './updater';

/** Answers `app_update_install` by sending `events` down the channel it was given. */
function installSends(events: unknown[]): void {
  invokeMock.mockImplementation(
    async (command: string, args: { onEvent: { onmessage: (e: unknown) => void } }) => {
      if (command !== 'app_update_install') throw new Error(`unexpected ${command}`);
      for (const event of events) args.onEvent.onmessage(event);
    },
  );
}

beforeEach(() => {
  invokeMock.mockReset();
  relaunchMock.mockReset();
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

  it('installUpdate simulates progress to 100, signals completion, never installs', async () => {
    vi.stubEnv('VITE_FAKE_UPDATE', '2.0.0');
    vi.useFakeTimers();
    const progress: Array<[number, number | null]> = [];
    const done = vi.fn();
    const p = installUpdate((received, total) => progress.push([received, total]), done);
    await vi.advanceTimersByTimeAsync(200 * 6 + 50);
    await p;
    expect(progress.at(-1)).toEqual([100, 100]);
    expect(done).toHaveBeenCalledOnce();
    expect(invokeMock).not.toHaveBeenCalled();
    vi.useRealTimers();
  });

  it('relaunchApp is a no-op (does not kill the dev app)', async () => {
    vi.stubEnv('VITE_FAKE_UPDATE', '2.0.0');
    await relaunchApp();
    expect(relaunchMock).not.toHaveBeenCalled();
  });

  it('with fake off, checkForUpdate asks Rust', async () => {
    invokeMock.mockResolvedValue(null);
    expect(await checkForUpdate()).toBeNull();
    expect(invokeMock).toHaveBeenCalledWith('app_update_check', { timeoutMs: 30_000 });
  });
});

describe('checkForUpdate', () => {
  it("returns Rust's summary of the update it found", async () => {
    invokeMock.mockResolvedValue({ version: '1.6.0', currentVersion: '1.5.4', notes: 'Bug fixes' });
    expect(await checkForUpdate(5_000)).toEqual({
      version: '1.6.0',
      currentVersion: '1.5.4',
      notes: 'Bug fixes',
    });
    expect(invokeMock).toHaveBeenCalledWith('app_update_check', { timeoutMs: 5_000 });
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
  it.each([
    [
      'accumulates byte progress',
      [
        { event: 'Started', data: { contentLength: 100 } },
        { event: 'Progress', data: { chunkLength: 40 } },
        { event: 'Progress', data: { chunkLength: 60 } },
        { event: 'Finished' },
      ],
      [
        [0, 100],
        [40, 100],
        [100, 100],
        [100, 100],
      ],
    ],
    [
      'handles a missing contentLength (unknown total)',
      [
        { event: 'Started', data: { contentLength: null } },
        { event: 'Progress', data: { chunkLength: 25 } },
        { event: 'Finished' },
      ],
      [
        [0, null],
        [25, null],
        [25, null],
      ],
    ],
  ])('%s', async (_name, events, expected) => {
    installSends(events);
    const progress: Array<[number, number | null]> = [];
    await installUpdate((received, total) => progress.push([received, total]));
    expect(progress).toEqual(expected);
  });

  it('fires onDownloadComplete on the Finished event', async () => {
    installSends([
      { event: 'Started', data: { contentLength: 50 } },
      { event: 'Progress', data: { chunkLength: 50 } },
      { event: 'Finished' },
    ]);
    const onDownloadComplete = vi.fn();
    await installUpdate(undefined, onDownloadComplete);
    expect(onDownloadComplete).toHaveBeenCalledOnce();
  });

  it('leaves the restart to Rust, which saves the open note on the way out', async () => {
    installSends([]);
    await installUpdate();
    expect(invokeMock).toHaveBeenCalledOnce();
    expect(relaunchMock).not.toHaveBeenCalled();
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
