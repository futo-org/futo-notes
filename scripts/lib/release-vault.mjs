// The release vault (`futo-notes` in the Documents folder, the release app's default root:
// apps/tauri/src-tauri/src/vault_location.rs) holds a person's real notes, and nothing a dev
// launch or a story harness does may reach it (AGENTS.md M3). A path is compared by what it
// names on disk, not by its spelling: a symlink, a `..`, a doubled slash or another letter case
// on a case-insensitive disk all name the same folder, and a string comparison let each one
// through. Used by scripts/tauri-dev.mjs and tests/lib/desktop-editor-story.mjs.
import { spawnSync } from 'node:child_process';
import { realpathSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';

/** The release vault for `home`: `~/Documents/futo-notes`. */
export function releaseVaultPath(home = homedir()) {
  return join(home, 'Documents', 'futo-notes');
}

/** Every folder the release app of `home` may take for its vault: `~/Documents/futo-notes`,
 *  and on Linux `futo-notes` in the Documents folder XDG names (`user-dirs.dirs`, which the
 *  release app reads), wherever that was moved to. */
export function releaseVaultPaths(home = homedir()) {
  const paths = [releaseVaultPath(home)];
  const documents = process.platform === 'linux' ? xdgDocuments(home) : null;
  if (documents) paths.push(join(documents, 'futo-notes'));
  return paths;
}

/** The XDG Documents folder of `home` (`xdg-user-dir`), or null when none is named. */
function xdgDocuments(home) {
  const configHome =
    home === homedir() && process.env.XDG_CONFIG_HOME
      ? process.env.XDG_CONFIG_HOME
      : join(home, '.config');
  const asked = spawnSync('xdg-user-dir', ['DOCUMENTS'], {
    env: { ...process.env, HOME: home, XDG_CONFIG_HOME: configHome },
    encoding: 'utf8',
  });
  const folder = asked.status === 0 ? asked.stdout.trim() : '';
  // With no Documents named, xdg-user-dir answers the home folder itself.
  return folder && resolve(folder) !== resolve(home) ? folder : null;
}

/** `path` with every symlink of the part of it that exists resolved: the nearest existing
 *  ancestor's real path, then the rest as written. */
export function canonicalPath(path) {
  const rest = [];
  for (let at = resolve(path); ; at = dirname(at)) {
    try {
      return join(realpathSync.native(at), ...rest);
    } catch {
      if (dirname(at) === at) return resolve(path);
      rest.unshift(basename(at));
    }
  }
}

/** The folder `path` names, as one value two spellings of it share: its device and inode while
 *  it exists, else its canonical path (case-folded where the disk may ignore case). */
function identity(path) {
  try {
    const { dev, ino } = statSync(path);
    return `inode ${dev}:${ino}`;
  } catch {
    const canonical = canonicalPath(path);
    return `path ${process.platform === 'linux' ? canonical : canonical.toLowerCase()}`;
  }
}

/** `path` and each folder above it, nearest first. */
function upwards(path) {
  const folders = [];
  for (let at = canonicalPath(path); ; at = dirname(at)) {
    folders.push(at);
    if (dirname(at) === at) return folders;
  }
}

/** How `path` stands to a release vault of `home`: `'is'` it, `'inside'` it, `'contains'` it
 *  (a folder above it, whose notes a dev app would walk into), or null when apart; with the
 *  vault it stands so to. */
function relationTo(path, home) {
  const [own, ...above] = upwards(path).map(identity);
  for (const vaultPath of releaseVaultPaths(home)) {
    const vault = identity(vaultPath);
    if (own === vault) return { relation: 'is', vaultPath };
    if (above.includes(vault)) return { relation: 'inside', vaultPath };
    if (upwards(vaultPath).slice(1).map(identity).includes(own)) {
      return { relation: 'contains', vaultPath };
    }
  }
  return null;
}

/** How `path` stands to the release vault of `home`: `'is'`, `'inside'`, `'contains'`, or
 *  null when apart. */
export function releaseVaultRelation(path, home = homedir()) {
  return relationTo(path, home)?.relation ?? null;
}

/** Why a dev app or a story must not use `path` as its vault, or null when it may. */
export function releaseVaultRefusal(path, home = homedir()) {
  const found = relationTo(path, home);
  if (!found) return null;
  const where = { is: 'is', inside: 'is inside', contains: 'holds' }[found.relation];
  return `${path} (${canonicalPath(path)}) ${where} the release vault ${found.vaultPath}`;
}
