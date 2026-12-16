// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

const native = vi.hoisted(() => ({
  convertFileSrc: vi.fn((path: string) => `asset://${path}`),
  exists: vi.fn<(path: string) => Promise<boolean>>(),
  getVersion: vi.fn<() => Promise<string>>(),
  invoke: vi.fn<(command: string, args?: unknown) => Promise<unknown>>(),
  isAbsolute: vi.fn<(path: string) => Promise<boolean>>(),
  listen: vi.fn(),
  mkdir: vi.fn(),
  open: vi.fn(),
  readDir: vi.fn(),
  readFile: vi.fn(),
  readTextFile: vi.fn(),
  remove: vi.fn(),
  rename: vi.fn(),
  stat: vi.fn(),
  writeFile: vi.fn(),
  writeClipboardText: vi.fn(),
  writeTextFile: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: native.convertFileSrc,
  invoke: native.invoke,
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: native.listen }));
vi.mock('@tauri-apps/api/app', () => ({ getVersion: native.getVersion }));
vi.mock('@tauri-apps/api/path', () => ({ isAbsolute: native.isAbsolute }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: native.open }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: native.writeClipboardText }));
vi.mock('@tauri-apps/plugin-fs', () => ({
  exists: native.exists,
  mkdir: native.mkdir,
  readDir: native.readDir,
  readFile: native.readFile,
  readTextFile: native.readTextFile,
  remove: native.remove,
  rename: native.rename,
  stat: native.stat,
  writeFile: native.writeFile,
  writeTextFile: native.writeTextFile,
}));

const DEFAULT_ROOT = '/home/user/Documents/futo-notes';

function installCommandDefaults(): void {
  native.invoke.mockImplementation(async (command: string) => {
    if (command === 'notes_dir_override_load') return null;
    if (command === 'notes_dir_override_save') return undefined;
    if (command === 'resolve_default_notes_root') return DEFAULT_ROOT;
    if (command === 'resolve_notes_root') return DEFAULT_ROOT;
    if (command === 'fs_start_watcher') return undefined;
    throw new Error(`unexpected invoke: ${command}`);
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.resetModules();
  installCommandDefaults();
  native.exists.mockResolvedValue(false);
  native.getVersion.mockResolvedValue('1.2.3');
  native.isAbsolute.mockImplementation(async (path: string) => path.startsWith('/'));
  native.listen.mockResolvedValue(vi.fn());
  native.mkdir.mockResolvedValue(undefined);
  native.open.mockResolvedValue(null);
  native.readDir.mockResolvedValue([]);
  native.readFile.mockRejectedValue(
    'failed to open file at path: /missing with error: No such file or directory (os error 2)',
  );
  native.readTextFile.mockRejectedValue(
    'failed to open file at path: /missing with error: No such file or directory (os error 2)',
  );
  native.remove.mockResolvedValue(undefined);
  native.rename.mockResolvedValue(undefined);
  native.stat.mockResolvedValue({ size: 0, mtime: null });
  native.writeFile.mockResolvedValue(undefined);
  native.writeClipboardText.mockResolvedValue(undefined);
  native.writeTextFile.mockResolvedValue(undefined);
});

describe('Tauri adapter plugin calls', () => {
  // RC-95: raw plugin calls (not `invoke`) hang on WebKitGTK when their JSON
  // carries a lone surrogate, so their string arguments are repaired first.
  it('sends the plugins only well-formed strings', async () => {
    const { tauriFS } = await import('../tauri');

    await tauriFS.writeClipboardText('copy \uD83D me \uD83D\uDE00');
    expect(native.writeClipboardText).toHaveBeenCalledWith('copy \uFFFD me \uD83D\uDE00');

    await tauriFS.readAppData('.bad\uDC00name.json');
    expect(native.readTextFile).toHaveBeenCalledWith(`${DEFAULT_ROOT}/.bad\uFFFDname.json`);
  });
});

describe('Tauri adapter public contract', () => {
  it('writes text through the native clipboard plugin', async () => {
    const { tauriFS } = await import('../tauri');

    await tauriFS.writeClipboardText('/notes/example.md');

    expect(native.writeClipboardText).toHaveBeenCalledWith('/notes/example.md');
  });

  it('translates only missing app-data operations into absence sentinels', async () => {
    const { tauriFS } = await import('../tauri');

    expect(await tauriFS.readAppData('.missing.json')).toBeNull();
    native.readDir.mockRejectedValueOnce(
      'failed to read directory at path: /missing with error: No such file or directory (os error 2)',
    );
    expect(await tauriFS.listAppData('.missing')).toEqual([]);
    native.remove.mockRejectedValueOnce(
      'failed to get metadata of path: /missing.json with error: No such file or directory (os error 2)',
    );
    await expect(tauriFS.deleteAppData('.missing.json')).resolves.toBeUndefined();

    native.exists.mockResolvedValueOnce(true);
    native.readTextFile.mockRejectedValueOnce(new Error('Operation not permitted'));
    await expect(tauriFS.readAppData('.private.json')).rejects.toThrow('Operation not permitted');
  });

  it('lists every readable vault file, folders included, with normalized metadata', async () => {
    const { tauriFS } = await import('../tauri');
    const modified = new Date('2026-07-15T12:00:00Z');
    native.readDir.mockImplementation(async (directory: string) => {
      if (directory === DEFAULT_ROOT) {
        return [
          { name: 'kept.png', isFile: true },
          { name: 'trip', isDirectory: true },
          { name: '.crashlogs', isDirectory: true },
          { name: 'elsewhere', isDirectory: true, isSymlink: true },
          { name: 'unreadable.png', isFile: true },
        ];
      }
      if (directory === `${DEFAULT_ROOT}/trip`) return [{ name: 'nested.png', isFile: true }];
      throw new Error(`unexpected readDir: ${directory}`);
    });
    native.stat.mockImplementation(async (path: string) => {
      if (path.endsWith('unreadable.png')) throw new Error('broken symlink');
      return { size: 9, mtime: modified };
    });

    expect(await tauriFS.listVaultFiles((path) => path.endsWith('.png'))).toEqual([
      { name: 'kept.png', size: 9, mtime: modified.getTime() },
      { name: 'trip/nested.png', size: 9, mtime: modified.getTime() },
    ]);
  });

  it('rejects delete paths that leave the vault, before plugin I/O', async () => {
    const { tauriFS } = await import('../tauri');

    await expect(tauriFS.deleteFile('../secret.png')).rejects.toThrow('path traversal blocked');
    expect(native.invoke).not.toHaveBeenCalled();
    expect(native.mkdir).not.toHaveBeenCalled();
    expect(native.remove).not.toHaveBeenCalled();
  });

  it('delegates native capabilities and preserves command failures', async () => {
    const { tauriFS } = await import('../tauri');
    native.open.mockResolvedValueOnce('/tmp/photo.png');
    native.readFile.mockResolvedValueOnce(new Uint8Array([1, 2, 3]));

    expect(await tauriFS.pickImages!({ limit: 1, filterName: 'Images' })).toEqual([
      { bytes: expect.any(ArrayBuffer), extension: 'png' },
    ]);
    expect(native.open).toHaveBeenCalledWith(
      expect.objectContaining({
        multiple: false,
        filters: [{ name: 'Images', extensions: expect.any(Array) }],
      }),
    );
    expect(await tauriFS.getAppVersion()).toBe('1.2.3');
  });

  it('picks several images and never returns more than the limit', async () => {
    const { tauriFS } = await import('../tauri');
    native.open.mockResolvedValueOnce(['/tmp/a.png', '/tmp/b.jpg', '/tmp/c.webp', '/tmp/d.gif']);
    native.readFile.mockResolvedValue(new Uint8Array([9]));

    const picked = await tauriFS.pickImages!({ limit: 3, filterName: 'Images' });

    expect(picked.map((image) => image.extension)).toEqual(['png', 'jpg', 'webp']);
    expect(native.open).toHaveBeenCalledWith(expect.objectContaining({ multiple: true }));
  });

  it('reads the extension off the basename, falling back to jpg when there is none', async () => {
    const { tauriFS } = await import('../tauri');
    native.open.mockResolvedValueOnce(['/Users/a.b/photo', '/tmp/shot.PNG', '/tmp/.png']);
    native.readFile.mockResolvedValue(new Uint8Array([7]));

    const picked = await tauriFS.pickImages!({ limit: 3, filterName: 'Images' });

    expect(picked.map((image) => image.extension)).toEqual(['jpg', 'png', 'jpg']);
  });

  it('rejects a picked file whose extension is not an accepted image type', async () => {
    const { tauriFS } = await import('../tauri');
    native.open.mockResolvedValueOnce('/tmp/payload.exe');
    native.readFile.mockClear();

    await expect(tauriFS.pickImages!({ limit: 1, filterName: 'Images' })).rejects.toThrow(
      'disallowed image extension',
    );
    expect(native.readFile).not.toHaveBeenCalled();
  });

  it('preserves the shipped open-tab persistence shape in .app-config.json', async () => {
    native.invoke.mockImplementation(async (command: string) => {
      if (command === 'app_data_write') return undefined;
      if (command === 'notes_dir_override_load') return null;
      if (command === 'resolve_default_notes_root') return DEFAULT_ROOT;
      if (command === 'resolve_notes_root') return DEFAULT_ROOT;
      throw new Error(`unexpected invoke: ${command}`);
    });
    const { saveConfig } = await import('../tauri');
    native.exists.mockResolvedValue(true);
    native.readTextFile.mockResolvedValueOnce(JSON.stringify({ sidebarWidth: 280 }));
    const openTabs = {
      tabs: [
        {
          id: 'tab-1',
          noteId: 'Projects/Roadmap',
          pendingFolder: 'Projects',
          state: { scroll: 125, selFrom: 3, selTo: 8 },
        },
      ],
      activeTabId: 'tab-1',
    };

    await saveConfig({ openTabs });

    const [, write] = native.invoke.mock.calls.find(([command]) => command === 'app_data_write')!;
    expect(JSON.parse((write as { content: string }).content)).toEqual({
      sidebarWidth: 280,
      openTabs,
    });
  });

  it('never hands a refused folder to the filesystem adapter: nothing is read, listed or deleted there', async () => {
    const refusal =
      "FUTO Notes won't open that folder /home/user/Notes: a production install of FUTO Notes uses it. Choose another folder.";
    native.invoke.mockImplementation(async (command: string) => {
      if (command === 'notes_dir_override_load') return '/home/user/Notes';
      if (command === 'resolve_default_notes_root') return DEFAULT_ROOT;
      if (command === 'resolve_notes_root') throw refusal;
      throw new Error(`unexpected invoke: ${command}`);
    });
    const { tauriFS } = await import('../tauri');

    await expect(tauriFS.readAppData('.settings.json')).rejects.toBe(refusal);
    await expect(tauriFS.listAppData('.')).rejects.toBe(refusal);
    await expect(tauriFS.deleteFile('stale.tmp')).rejects.toBe(refusal);
    expect(native.readTextFile).not.toHaveBeenCalled();
    expect(native.readDir).not.toHaveBeenCalled();
    expect(native.remove).not.toHaveBeenCalled();
  });

  it('caches the active root until changing the override invalidates it', async () => {
    let override: string | null = null;
    native.invoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === 'notes_dir_override_load') return override;
      if (command === 'resolve_default_notes_root') return DEFAULT_ROOT;
      if (command === 'resolve_notes_root') return override ?? DEFAULT_ROOT;
      if (command === 'notes_dir_override_save') {
        override = (args as { dir: string | null }).dir;
        return undefined;
      }
      throw new Error(`unexpected invoke: ${command}`);
    });
    const { setNotesDir, tauriFS } = await import('../tauri');

    await tauriFS.readAppData('.one.json');
    await tauriFS.readAppData('.two.json');
    expect(
      native.invoke.mock.calls.filter(([command]) => command === 'resolve_notes_root'),
    ).toHaveLength(1);

    await setNotesDir('/custom/notes');
    await tauriFS.readAppData('.three.json');
    expect(native.readTextFile).toHaveBeenLastCalledWith('/custom/notes/.three.json');
  });
});

describe('Tauri adapter listener lifecycle', () => {
  it('coalesces concurrent watcher starts into one Rust command', async () => {
    let finishStart!: () => void;
    native.invoke.mockImplementation(
      (command: string) =>
        new Promise((resolve, reject) => {
          if (command !== 'fs_start_watcher') {
            reject(new Error(`unexpected invoke: ${command}`));
            return;
          }
          finishStart = () => resolve(undefined);
        }),
    );
    const { onFileChange } = await import('../tauri');

    const stopFirst = onFileChange(vi.fn());
    const stopSecond = onFileChange(vi.fn());

    expect(native.invoke).toHaveBeenCalledTimes(1);
    finishStart();
    stopFirst();
    stopSecond();
  });

  it('forwards native payloads and requests the Rust-owned watcher', async () => {
    let deliver: ((event: { payload: unknown }) => void) | undefined;
    native.listen.mockImplementation(async (_name: string, callback: typeof deliver) => {
      deliver = callback;
      return vi.fn();
    });
    const callback = vi.fn();
    const { onFileChange } = await import('../tauri');

    const stop = onFileChange(callback);
    await vi.waitFor(() => expect(deliver).toBeTypeOf('function'));
    deliver!({ payload: { type: 'rename', filename: 'new.md', from: 'old.md' } });

    expect(callback).toHaveBeenCalledWith({
      type: 'rename',
      filename: 'new.md',
      from: 'old.md',
    });
    expect(native.invoke).toHaveBeenCalledWith('fs_start_watcher');
    stop();
  });

  it('disposes a file-change unlistener that resolves after subscription teardown', async () => {
    let finishRegistration!: (cleanup: () => void) => void;
    const cleanup = vi.fn();
    native.listen.mockReturnValueOnce(
      new Promise((resolve) => {
        finishRegistration = resolve;
      }),
    );
    const { onFileChange } = await import('../tauri');

    const stop = onFileChange(vi.fn());
    stop();
    stop();
    finishRegistration(cleanup);

    await vi.waitFor(() => expect(cleanup).toHaveBeenCalledOnce());
  });
});

describe('Tauri adapter app-data writes', () => {
  // Written by the Rust vault engine, like a note: atomically, never recreating
  // a vanished custom root (crash 1739), and a refused write marks the vault
  // unusable (crash #1788).
  it('writes app data through the vault engine', async () => {
    native.invoke.mockImplementation(async (command: string) =>
      command === 'app_data_write' ? undefined : Promise.reject(new Error(command)),
    );
    const { tauriFS } = await import('../tauri');

    await tauriFS.writeAppData('.crashlogs/crash.json', 'durable');

    expect(native.invoke).toHaveBeenCalledWith('app_data_write', {
      path: '.crashlogs/crash.json',
      content: 'durable',
    });
    expect(native.writeTextFile).not.toHaveBeenCalled();
    expect(native.mkdir).not.toHaveBeenCalled();
  });

  it('reports a refused app-data write as a failed vault command', async () => {
    native.invoke.mockRejectedValue('create temporary file for vault path .app-state.json');
    const { tauriFS, onVaultCommandFailed } = await import('../tauri');
    const failed = vi.fn();
    onVaultCommandFailed(failed);

    await expect(tauriFS.writeAppData('.app-state.json', '{}')).rejects.toBe(
      'create temporary file for vault path .app-state.json',
    );
    expect(failed).toHaveBeenCalledOnce();
  });
});

describe('Tauri adapter vault images', () => {
  // Rust (`fs_image_path`) owns which file an image names and refuses one that leaves the
  // vault, is not an image, or is not a regular file; nothing is loaded for a refused one.
  it('loads no image Rust refuses', async () => {
    const { tauriFS } = await import('../tauri');
    native.invoke.mockRejectedValueOnce('not a vault image');

    await expect(tauriFS.getImageReferenceUrl('../outside/image.png')).rejects.toBe(
      'not a vault image',
    );
    expect(native.invoke).toHaveBeenCalledWith('fs_image_path', {
      image: { reference: '../outside/image.png' },
    });
    expect(native.invoke).not.toHaveBeenCalledWith('fs_read_image', expect.anything());
    expect(native.convertFileSrc).not.toHaveBeenCalled();
    expect(native.readFile).not.toHaveBeenCalled();
  });
});
