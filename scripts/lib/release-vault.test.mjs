// Every case runs in a temp HOME with its own `Documents/futo-notes`: never the real vault.
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  canonicalPath,
  releaseVaultPath,
  releaseVaultPaths,
  releaseVaultRefusal,
  releaseVaultRelation,
} from './release-vault.mjs';

let root;
let home;
let vault;
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'futo-release-vault-'));
  home = join(root, 'home');
  vault = releaseVaultPath(home);
  mkdirSync(vault, { recursive: true });
  mkdirSync(join(home, 'Documents', 'fake-notes'));
});
afterEach(() => {
  vi.unstubAllEnvs();
  rmSync(root, { recursive: true, force: true });
});

describe('releaseVaultRelation', () => {
  it('knows the vault however the path reaches it', () => {
    const alias = join(root, 'alias');
    symlinkSync(vault, alias);
    expect(releaseVaultRelation(vault, home)).toBe('is');
    expect(releaseVaultRelation(alias, home)).toBe('is');
    expect(releaseVaultRelation(`${home}/Documents/../Documents//futo-notes/`, home)).toBe('is');
    // A folder inside it that does not exist yet, reached through the alias.
    expect(releaseVaultRelation(join(alias, 'not', 'made'), home)).toBe('inside');
    // A folder above it: the dev app would walk into the real notes.
    expect(releaseVaultRelation(join(home, 'Documents'), home)).toBe('contains');
    const documentsAlias = join(root, 'docs');
    symlinkSync(join(home, 'Documents'), documentsAlias);
    expect(releaseVaultRelation(documentsAlias, home)).toBe('contains');
  });

  // `alias/..` with `alias` a link into the vault is the vault itself, as the OS (and the dev
  // app) reads it: the link is followed before the `..`, never collapsed away by spelling.
  it('follows a link before the `..` after it', () => {
    mkdirSync(join(vault, 'sub'));
    const alias = join(root, 'alias');
    symlinkSync(join(vault, 'sub'), alias);
    expect(canonicalPath(`${alias}/..`)).toBe(canonicalPath(vault));
    expect(releaseVaultRelation(`${alias}/..`, home)).toBe('is');
    expect(releaseVaultRelation(`${alias}/../new-notes`, home)).toBe('inside');
    expect(releaseVaultRefusal(`${alias}/../new-notes`, home)).not.toBeNull();
    // A link out of the vault, then `..`: apart from it, though the spelling passes through.
    const out = join(root, 'elsewhere', 'deep');
    mkdirSync(out, { recursive: true });
    symlinkSync(out, join(vault, 'out'));
    expect(releaseVaultRelation(`${vault}/out/..`, home)).toBeNull();
  });

  it('leaves a throwaway folder alone, linked or not', () => {
    const fake = join(home, 'Documents', 'fake-notes');
    const alias = join(root, 'fake-alias');
    symlinkSync(fake, alias);
    expect(releaseVaultRelation(fake, home)).toBeNull();
    expect(releaseVaultRelation(alias, home)).toBeNull();
    expect(releaseVaultRelation(join(root, 'elsewhere', 'notes'), home)).toBeNull();
    expect(releaseVaultRefusal(alias, home)).toBeNull();
    expect(releaseVaultRefusal(join(root, 'alias'), home)).toBeNull();
  });

  it('names where a refused path leads', () => {
    const alias = join(root, 'alias');
    symlinkSync(vault, alias);
    expect(releaseVaultRefusal(alias, home)).toBe(
      `${alias} (${canonicalPath(vault)}) is the release vault ${vault}`,
    );
  });
});

it.skipIf(process.platform !== 'linux')('knows a vault in a Documents folder XDG moved', () => {
  // Read from user-dirs.dirs as the app's `dirs` crate reads it: no `xdg-user-dir` needed.
  vi.stubEnv('PATH', '');
  const moved = join(home, 'Work');
  mkdirSync(join(moved, 'futo-notes'), { recursive: true });
  mkdirSync(join(home, '.config'), { recursive: true });
  writeFileSync(join(home, '.config', 'user-dirs.dirs'), 'XDG_DOCUMENTS_DIR="$HOME/Work"\n');
  const alias = join(home, 'Documents', 'fake-notes-link');
  symlinkSync(join(moved, 'futo-notes'), alias);
  expect(releaseVaultRelation(alias, home)).toBe('is');
  expect(releaseVaultRefusal(alias, home)).toContain(
    `the release vault ${join(moved, 'futo-notes')}`,
  );
  // The fixed ~/Documents/futo-notes is still refused too.
  expect(releaseVaultRelation(vault, home)).toBe('is');
});

describe('where Documents is not, or the person picked another folder', () => {
  const linux = { platform: 'linux', env: {} };
  const appData = () => join(home, '.local', 'share', 'com.futo.notes');

  it('knows the vault the app keeps in its data folder when there is no Documents folder', () => {
    const fallback = join(appData(), 'futo-notes');
    mkdirSync(fallback, { recursive: true });
    expect(releaseVaultRelation(fallback, home, linux)).toBe('is');
    expect(releaseVaultRelation(join(fallback, 'Projects'), home, linux)).toBe('inside');
  });

  it('knows a vault folder the release app was pointed at', () => {
    const picked = join(root, 'Synced', 'My Notes');
    mkdirSync(picked, { recursive: true });
    mkdirSync(appData(), { recursive: true });
    writeFileSync(join(appData(), 'notes-dir-override.json'), JSON.stringify({ notesDir: picked }));
    expect(releaseVaultRelation(picked, home, linux)).toBe('is');
    expect(releaseVaultRelation(join(root, 'Synced'), home, linux)).toBe('contains');
  });

  // On Linux and macOS a backslash is a letter of a name, not a separator.
  it.skipIf(process.platform === 'win32')('knows a vault whose name holds a backslash', () => {
    const picked = join(root, 'Synced\\My Notes');
    mkdirSync(picked);
    mkdirSync(appData(), { recursive: true });
    writeFileSync(join(appData(), 'notes-dir-override.json'), JSON.stringify({ notesDir: picked }));
    expect(releaseVaultRelation(picked, home, linux)).toBe('is');
    expect(releaseVaultRelation(join(picked, 'Projects'), home, linux)).toBe('inside');
    expect(releaseVaultRefusal(picked, home, linux)).not.toBeNull();
  });

  it('asks Windows where its Documents and app data folders are', () => {
    const windows = {
      platform: 'win32',
      env: { APPDATA: 'E:\\Roaming' },
      windowsDocuments: () => 'D:\\OneDrive\\Documents',
    };
    expect(releaseVaultPaths(home, windows)).toEqual(
      expect.arrayContaining([
        'D:\\OneDrive\\Documents\\futo-notes',
        'E:\\Roaming\\com.futo.notes\\futo-notes',
      ]),
    );
  });

  it('refuses every vault when Windows will not say where Documents is', () => {
    const silent = {
      platform: 'win32',
      env: { APPDATA: 'E:\\Roaming' },
      windowsDocuments: () => null,
    };
    expect(releaseVaultRefusal(join(root, 'elsewhere'), home, silent)).toMatch(
      /cannot be checked against the release vault: Windows did not say/,
    );
  });
});
