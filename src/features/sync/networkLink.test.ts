import { afterEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('$lib/platform', () => ({ isTauri: true }));
vi.mock('$lib/platform/tauri/invoke', () => ({ invoke }));

import { networkLinkUp, refreshNetworkLink } from './networkLink';

afterEach(() => {
  vi.useRealTimers();
  invoke.mockReset();
});

describe('refreshNetworkLink', () => {
  it('caches what the OS reports', async () => {
    invoke.mockResolvedValue(false);
    expect(await refreshNetworkLink()).toBe(false);
    expect(networkLinkUp()).toBe(false);
  });

  // The answer only labels failures, so an unanswerable question must never read as offline.
  it('counts a failed or hung check as a link', async () => {
    invoke.mockRejectedValue(new Error('command not found'));
    expect(await refreshNetworkLink()).toBe(true);

    vi.useFakeTimers();
    invoke.mockReturnValue(new Promise(() => {}));
    const pending = refreshNetworkLink();
    await vi.advanceTimersByTimeAsync(1_000);
    expect(await pending).toBe(true);
    expect(networkLinkUp()).toBe(true);
  });
});
