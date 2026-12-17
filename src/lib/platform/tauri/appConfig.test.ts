import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
  convertFileSrc: vi.fn((p: string) => `asset://${p}`),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

vi.mock('@tauri-apps/api/path', () => ({
  documentDir: vi.fn(() => Promise.resolve('/home/user/Documents')),
  appDataDir: vi.fn(() => Promise.resolve('/home/user/.local/share/com.futo.notes')),
  join: vi.fn((...parts: string[]) => Promise.resolve(parts.join('/'))),
  isAbsolute: vi.fn((p: string) => Promise.resolve(p.startsWith('/'))),
}));

vi.mock('@tauri-apps/plugin-fs', () => ({
  readTextFile: vi.fn(() =>
    Promise.reject(
      'failed to open file at path: /missing with error: No such file or directory (os error 2)',
    ),
  ),
  writeTextFile: vi.fn(() => Promise.resolve()),
  readFile: vi.fn(() =>
    Promise.reject(
      'failed to open file at path: /missing with error: No such file or directory (os error 2)',
    ),
  ),
  writeFile: vi.fn(() => Promise.resolve()),
  readDir: vi.fn(() => Promise.resolve([])),
  remove: vi.fn(() => Promise.resolve()),
  mkdir: vi.fn(() => Promise.resolve()),
  rename: vi.fn(() => Promise.resolve()),
  // The notes root exists (Rust creates it); app-data files do not unless a test says so.
  exists: vi.fn((path: string) => Promise.resolve(path === '/home/user/Documents/futo-notes')),
  stat: vi.fn(() => Promise.resolve({ mtime: new Date() })),
}));

vi.mock('@tauri-apps/api/app', () => ({
  getVersion: vi.fn(() => Promise.resolve('0.0.0-test')),
}));

import { invoke } from '@tauri-apps/api/core';
import {
  flushAppConfigWrites,
  getConfig,
  saveConfig,
  setNotesDir,
  loadOpenFoldersConfig,
} from '../tauri';

const mockInvoke = vi.mocked(invoke);
let appDataWrites: Array<{ path: string; content: string }> = [];

beforeEach(() => {
  vi.clearAllMocks();
  appDataWrites = [];
});

function setupInvokeMock(overrides: Partial<Record<string, unknown>> = {}) {
  const defaults: Record<string, unknown> = {
    notes_dir_override_load: null,
    notes_dir_override_save: undefined,
    resolve_default_notes_root: '/home/user/Documents/futo-notes',
    ...overrides,
  };
  // The root the filesystem adapter uses: the override when set, else the default.
  defaults.resolve_notes_root ??=
    (defaults.notes_dir_override_load as string | null) ?? defaults.resolve_default_notes_root;
  mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
    if (cmd === 'app_data_write') {
      appDataWrites.push(args as { path: string; content: string });
      return undefined;
    }
    if (cmd in defaults) return defaults[cmd];
    throw new Error(`unexpected invoke: ${cmd}`);
  });
}

function writtenConfig(): Record<string, unknown> {
  expect(appDataWrites.map((write) => write.path)).toEqual(['.app-config.json']);
  return JSON.parse(appDataWrites[0].content);
}

describe('getConfig', () => {
  it('returns default config when no override and no config file', async () => {
    setupInvokeMock();
    const cfg = await getConfig();
    expect(cfg.notesDir).toBe('/home/user/Documents/futo-notes');
    expect(cfg.isCustomDir).toBe(false);
    expect(cfg.defaultNotesDir).toBe('/home/user/Documents/futo-notes');
    expect(cfg.sidebarWidth).toBeUndefined();
  });

  it('returns custom dir when override is set, without recreating it', async () => {
    setupInvokeMock({ notes_dir_override_load: '/custom/notes' });
    const { mkdir } = await import('@tauri-apps/plugin-fs');
    const cfg = await getConfig();
    expect(cfg.notesDir).toBe('/custom/notes');
    expect(cfg.isCustomDir).toBe(true);
    expect(cfg.defaultNotesDir).toBe('/home/user/Documents/futo-notes');
    // Reading the config must not resurrect a vanished custom vault — see
    // `resolveNotesRoot`.
    expect(mkdir).not.toHaveBeenCalled();
  });

  // Crash 1739: a default root Windows refuses to create rejected here, outside
  // the recovery path. Rust creates it and `vault_status` reports the failure.
  it('never creates the default root itself', async () => {
    setupInvokeMock();
    const { mkdir } = await import('@tauri-apps/plugin-fs');
    await getConfig();
    expect(mkdir).not.toHaveBeenCalled();
  });

  it('reads the sidebar width from the config file', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockResolvedValueOnce(JSON.stringify({ sidebarWidth: 300 }));
    const cfg = await getConfig();
    expect(cfg.sidebarWidth).toBe(300);
  });

  it('degrades to defaults when the config read is denied (macOS EPERM)', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockRejectedValueOnce(
      new Error('Operation not permitted (os error 1)'),
    );
    const cfg = await getConfig();
    expect(cfg.notesDir).toBe('/home/user/Documents/futo-notes');
    expect(cfg.sidebarWidth).toBeUndefined();
  });

  it('handles invalid JSON in config file gracefully', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockResolvedValueOnce('not valid json{');
    const cfg = await getConfig();
    expect(cfg.sidebarWidth).toBeUndefined();
  });
});

describe('saveConfig', () => {
  // RC-101: a close 0.1-0.3 s after a click raced this write and left a
  // `.sf-tmp-*` in the vault; the exit now waits on this.
  it('flushAppConfigWrites resolves only after every queued write has landed', async () => {
    setupInvokeMock();
    const answer = mockInvoke.getMockImplementation()!;
    let releaseWrite!: () => void;
    mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd !== 'app_data_write') return answer(cmd, args as never);
      await new Promise<void>((resolve) => (releaseWrite = resolve));
      return answer(cmd, args as never);
    });

    void saveConfig({ sidebarWidth: 300 });
    let flushed = false;
    const flush = flushAppConfigWrites().then(() => (flushed = true));
    await vi.waitFor(() => expect(releaseWrite).toBeTypeOf('function'));
    await Promise.resolve();
    expect(flushed).toBe(false);
    expect(appDataWrites).toEqual([]);

    releaseWrite();
    await flush;
    expect(writtenConfig().sidebarWidth).toBe(300);
  });

  it('merges sidebarWidth into existing config', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    // A retired/unknown key (e.g. the removed graphSidebarWidth) must survive
    // a read-modify-write untouched — merges never clobber fields they don't own.
    vi.mocked(readTextFile).mockResolvedValueOnce(
      JSON.stringify({ sidebarWidth: 280, legacyField: 320 }),
    );

    await saveConfig({ sidebarWidth: 350 });
    const written = writtenConfig();
    expect(written.sidebarWidth).toBe(350);
    expect(written.legacyField).toBe(320);
  });

  it('can set a width to null', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockResolvedValueOnce(JSON.stringify({ sidebarWidth: 280 }));

    await saveConfig({ sidebarWidth: null });
    expect(writtenConfig().sidebarWidth).toBeNull();
  });

  it('persists openFolders alongside other config fields', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockResolvedValueOnce(JSON.stringify({ sidebarWidth: 280 }));

    await saveConfig({ openFolders: ['Projects', 'Projects/2026'] });
    const written = writtenConfig();
    expect(written.openFolders).toEqual(['Projects', 'Projects/2026']);
    expect(written.sidebarWidth).toBe(280);
  });

  it('does not write a partial config when the existing config read is denied', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockRejectedValueOnce(
      new Error('Operation not permitted (os error 1)'),
    );

    await expect(saveConfig({ sidebarWidth: 360 })).rejects.toThrow('Operation not permitted');
    expect(appDataWrites).toEqual([]);
  });

  it('serializes concurrent field updates so one writer cannot clobber another', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValue(true);
    vi.mocked(readTextFile).mockImplementation(
      async () => appDataWrites.at(-1)?.content ?? JSON.stringify({}),
    );

    const tabs = { tabs: [{ id: 'tab-1', noteId: 'Roadmap' }], activeTabId: 'tab-1' };
    await Promise.all([saveConfig({ sidebarWidth: 360 }), saveConfig({ openTabs: tabs })]);

    expect(JSON.parse(appDataWrites.at(-1)!.content)).toMatchObject({
      sidebarWidth: 360,
      openTabs: tabs,
    });
  });
});

describe('loadOpenFoldersConfig', () => {
  it('returns null when the config file has no openFolders entry', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockResolvedValueOnce(JSON.stringify({ sidebarWidth: 300 }));

    expect(await loadOpenFoldersConfig()).toBeNull();
  });

  it('returns null when the config file is missing', async () => {
    setupInvokeMock();
    const { exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(false);

    expect(await loadOpenFoldersConfig()).toBeNull();
  });

  it('returns the persisted folder paths and filters non-strings', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockResolvedValueOnce(
      JSON.stringify({ openFolders: ['Projects', 42, 'Projects/2026', null] }),
    );

    expect(await loadOpenFoldersConfig()).toEqual(['Projects', 'Projects/2026']);
  });

  it('returns an empty array when openFolders was persisted as []', async () => {
    setupInvokeMock();
    const { readTextFile, exists } = await import('@tauri-apps/plugin-fs');
    vi.mocked(exists).mockResolvedValueOnce(true);
    vi.mocked(readTextFile).mockResolvedValueOnce(JSON.stringify({ openFolders: [] }));

    expect(await loadOpenFoldersConfig()).toEqual([]);
  });
});

describe('setNotesDir', () => {
  it('saves override for absolute path', async () => {
    const overrideSaves: unknown[] = [];
    mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === 'notes_dir_override_save') {
        overrideSaves.push(args);
        return undefined;
      }
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    await setNotesDir('/new/notes/dir');
    expect(overrideSaves).toEqual([{ dir: '/new/notes/dir' }]);
  });

  it('clears override when dir is null', async () => {
    const overrideSaves: unknown[] = [];
    mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === 'notes_dir_override_save') {
        overrideSaves.push(args);
        return undefined;
      }
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    await setNotesDir(null);
    expect(overrideSaves).toEqual([{ dir: null }]);
  });

  it('rejects relative paths', async () => {
    await expect(setNotesDir('relative/path')).rejects.toThrow('path must be absolute');
  });
});
