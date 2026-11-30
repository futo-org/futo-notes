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

it.each([
  'No such file or directory (os error 2)',
  'The system cannot find the file specified. (os error 2)',
  'The system cannot find the path specified. (os error 3)',
  'Das System kann die angegebene Datei nicht finden. (os error 2)',
])('treats missing app data as absent when the plugin reports %s', async (osError) => {
  fs.readTextFile.mockRejectedValueOnce(
    `failed to open file at path: /vault/.app-config.json with error: ${osError}`,
  );
  expect(await storage().readAppData('.app-config.json')).toBeNull();
});

it('propagates read failures other than a missing file', async () => {
  fs.readTextFile.mockRejectedValueOnce(new Error('permission denied'));
  await expect(storage().readAppData('.app-state.json')).rejects.toThrow('permission denied');
});

it.each([
  'failed to open file at path: /cannot find the file specified/NotFound/.app-config.json with error: Access is denied. (os error 5)',
  'forbidden path: /vault with error: cannot find the notes/.app-config.json',
])(
  'propagates a rejection that is not a missing file even when its path says so: %s',
  async (rejection) => {
    fs.readTextFile.mockRejectedValueOnce(rejection);
    await expect(storage().readAppData('.app-config.json')).rejects.toBe(rejection);
  },
);

it.each([
  [1, 0],
  [0, 1],
])(
  'starts both startup sweeps together and waits for both (sweep %i finishes first)',
  async (first, second) => {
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
    releases[first]([]);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(done).toBe(false);
    releases[second]([]);
    await sweeping;
    expect(done).toBe(true);
  },
);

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
