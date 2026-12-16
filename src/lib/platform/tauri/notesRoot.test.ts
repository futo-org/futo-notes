import { readFileSync } from 'node:fs';

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

vi.mock('@tauri-apps/plugin-fs', () => ({
  mkdir: vi.fn(),
}));

import {
  resolveNotesRoot,
  resolveDefaultNotesRoot,
  loadNotesDirOverride,
  saveNotesDirOverride,
  vaultDisplayPath,
  vaultStatus,
} from './notesRoot';
import { invoke } from '@tauri-apps/api/core';
import { mkdir } from '@tauri-apps/plugin-fs';

const mockInvoke = vi.mocked(invoke);
const mockMkdir = vi.mocked(mkdir);

beforeEach(() => {
  vi.clearAllMocks();
});

describe('loadNotesDirOverride', () => {
  it('returns override path when set', async () => {
    mockInvoke.mockResolvedValueOnce('/custom/notes');
    const result = await loadNotesDirOverride();
    expect(result).toBe('/custom/notes');
    expect(mockInvoke).toHaveBeenCalledWith('notes_dir_override_load');
  });

  it('returns null when no override', async () => {
    mockInvoke.mockResolvedValueOnce(null);
    const result = await loadNotesDirOverride();
    expect(result).toBeNull();
  });
});

describe('saveNotesDirOverride', () => {
  it('saves a custom directory', async () => {
    mockInvoke.mockResolvedValueOnce(undefined);
    await saveNotesDirOverride('/custom/notes');
    expect(mockInvoke).toHaveBeenCalledWith('notes_dir_override_save', { dir: '/custom/notes' });
  });

  it('clears override by passing null', async () => {
    mockInvoke.mockResolvedValueOnce(undefined);
    await saveNotesDirOverride(null);
    expect(mockInvoke).toHaveBeenCalledWith('notes_dir_override_save', { dir: null });
  });
});

describe('resolveDefaultNotesRoot', () => {
  it('delegates to Rust (honors FUTO_NOTES_DATA_DIR)', async () => {
    mockInvoke.mockResolvedValueOnce('/tmp/wt-test-data/notes');
    const result = await resolveDefaultNotesRoot();
    expect(result).toBe('/tmp/wt-test-data/notes');
    expect(mockInvoke).toHaveBeenCalledWith('resolve_default_notes_root');
  });

  it('returns the Documents/futo-notes path in production', async () => {
    mockInvoke.mockResolvedValueOnce('/home/user/Documents/futo-notes');
    const result = await resolveDefaultNotesRoot();
    expect(result).toBe('/home/user/Documents/futo-notes');
  });

  it('keeps environment isolation and the debug/production split Rust-owned', () => {
    const rustSource = readFileSync(
      new URL('../../../../apps/tauri/src-tauri/src/vault_location.rs', import.meta.url),
      'utf8',
    );

    expect(rustSource).toMatch(
      /if let Some\(data_dir\) = environment_data_dir\(\) \{\s*return Ok\(data_dir\.join\("notes"\)\);/,
    );
    // A debug build, or a dev identifier (the release-mode localdev build), is
    // `fake-notes`; only a production identifier in a release build is `futo-notes`.
    expect(rustSource).toMatch(
      /fn default_folder_name\(debug_build: bool, identifier: &str\) -> &'static str \{\s*if debug_build \|\| [^{]*is_dev_identifier\(identifier\)\s*\{\s*"fake-notes"\s*\} else \{\s*"futo-notes"/,
    );
  });
});

describe('resolveNotesRoot', () => {
  it('asks Rust, which judges the folder before handing it out, and creates nothing', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'resolve_notes_root') return '/custom/notes';
      throw new Error(`unexpected invoke: ${cmd}`);
    });
    const result = await resolveNotesRoot();
    expect(result).toBe('/custom/notes');
    // `mkdir -p` succeeds under any writable ancestor, so recreating a custom root
    // here would silently replace a vanished vault (unmounted drive, revoked sandbox
    // grant) with an empty directory and defeat Rust's `Notes folder unavailable`.
    // A custom root is created once, when it is picked. Crash 1739: Windows refused
    // a mkdir here and the rejection escaped the recovery path.
    expect(mockMkdir).not.toHaveBeenCalled();
  });

  it('never resolves a folder the owner rule refused: the rejection reaches the caller', async () => {
    const refusal =
      "FUTO Notes won't open that folder /home/u/Notes: a production install of FUTO Notes uses it. Choose another folder.";
    mockInvoke.mockImplementation(async (cmd: string) => {
      // The override and the default are still readable for Settings; neither is
      // the way to a root.
      if (cmd === 'notes_dir_override_load') return '/home/u/Notes';
      if (cmd === 'resolve_default_notes_root') return '/home/u/Documents/fake-notes';
      if (cmd === 'resolve_notes_root') throw refusal;
      throw new Error(`unexpected invoke: ${cmd}`);
    });
    await expect(resolveNotesRoot()).rejects.toBe(refusal);
  });
});

describe('vaultStatus', () => {
  it('delegates to Rust, which answers for an unreachable vault too', async () => {
    mockInvoke.mockResolvedValueOnce({
      displayPath: '/home/user/Notes',
      isCustom: true,
      available: false,
      deletesArePermanent: true,
    });
    const status = await vaultStatus();
    expect(mockInvoke).toHaveBeenCalledWith('vault_status');
    expect(status.available).toBe(false);
    expect(status.isCustom).toBe(true);
    expect(status.displayPath).toBe('/home/user/Notes');
  });
});

describe('vaultDisplayPath', () => {
  it('resolves a picked directory to the name the user recognizes', async () => {
    mockInvoke.mockResolvedValueOnce('/home/user/Notes');
    const shown = await vaultDisplayPath('/run/user/1000/doc/A1b2C3/Notes');
    expect(mockInvoke).toHaveBeenCalledWith('vault_display_path', {
      dir: '/run/user/1000/doc/A1b2C3/Notes',
    });
    expect(shown).toBe('/home/user/Notes');
  });
});
