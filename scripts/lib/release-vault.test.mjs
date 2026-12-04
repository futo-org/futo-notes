// Every case runs in a temp HOME with its own `Documents/futo-notes`: never the real vault.
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  canonicalPath,
  releaseVaultPath,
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
afterEach(() => rmSync(root, { recursive: true, force: true }));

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
