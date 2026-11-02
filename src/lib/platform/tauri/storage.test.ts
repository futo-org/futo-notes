import { beforeEach, expect, it, vi } from 'vitest';

const fs = vi.hoisted(() => ({
  exists: vi.fn(),
  readTextFile: vi.fn(),
  readDir: vi.fn(),
  remove: vi.fn(),
  stat: vi.fn(),
}));
vi.mock('@tauri-apps/plugin-fs', () => fs);
vi.mock('./vaultCommands', () => ({ invokeVaultCommand: vi.fn() }));
import { createTauriStorage } from './storage';

beforeEach(() => vi.resetAllMocks());
const storage = () => createTauriStorage({ getNotesRoot: async () => '/vault' });

it('reads app data without waiting for an existence probe', async () => {
  fs.exists.mockReturnValue(new Promise(() => {}));
  fs.readTextFile.mockResolvedValue('{}');
  const reading = storage().readAppData('.app-state.json');
  await Promise.resolve();
  await Promise.resolve();
  expect(fs.readTextFile).toHaveBeenCalledWith('/vault/.app-state.json');
  expect(fs.exists).not.toHaveBeenCalled();
  expect(await reading).toBe('{}');
});

it('treats missing app data as absent and propagates other read failures', async () => {
  fs.readTextFile.mockRejectedValueOnce(new Error('No such file'));
  expect(await storage().readAppData('.app-state.json')).toBeNull();
  fs.readTextFile.mockRejectedValueOnce(new Error('permission denied'));
  await expect(storage().readAppData('.app-state.json')).rejects.toThrow('permission denied');
});

it('starts both startup directory sweeps before either completes and waits for both', async () => {
  const releases: Array<(entries: []) => void> = [];
  fs.readDir.mockImplementation(() => new Promise<[]>((resolve) => releases.push(resolve)));
  let done = false;
  const sweeping = storage()
    .sweepStaleTemps()
    .then(() => {
      done = true;
    });
  await Promise.resolve();
  expect(fs.readDir.mock.calls).toEqual([['/vault'], ['/vault/.crashlogs']]);
  releases[1]([]);
  await Promise.resolve();
  expect(done).toBe(false);
  releases[0]([]);
  await sweeping;
  expect(done).toBe(true);
});

it('still times out a stalled read', async () => {
  vi.useFakeTimers();
  try {
    fs.readTextFile.mockReturnValue(new Promise(() => {}));
    const reading = storage().readAppData('.app-state.json');
    const rejected = expect(reading).rejects.toThrow('timed out after 8000ms');
    await vi.advanceTimersByTimeAsync(8000);
    await rejected;
  } finally {
    vi.useRealTimers();
  }
});
