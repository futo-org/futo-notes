// The release vault (`~/Documents/futo-notes`) holds a person's real notes, and nothing a dev
// launch or a story harness does may reach it (AGENTS.md M3). A path is compared by what it
// names on disk, not by its spelling: a symlink, a `..`, a doubled slash or another letter case
// on a case-insensitive disk all name the same folder, and a string comparison let each one
// through. Used by scripts/tauri-dev.mjs and tests/lib/desktop-editor-story.mjs.
import { realpathSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';

/** The release vault for `home`. */
export function releaseVaultPath(home = homedir()) {
  return join(home, 'Documents', 'futo-notes');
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

/** How `path` stands to the release vault of `home`: `'is'` it, `'inside'` it, `'contains'` it
 *  (a folder above it, whose notes a dev app would walk into), or null when apart. */
export function releaseVaultRelation(path, home = homedir()) {
  const vault = identity(releaseVaultPath(home));
  const [own, ...above] = upwards(path).map(identity);
  if (own === vault) return 'is';
  if (above.includes(vault)) return 'inside';
  if (upwards(releaseVaultPath(home)).slice(1).map(identity).includes(own)) return 'contains';
  return null;
}

/** Why a dev app or a story must not use `path` as its vault, or null when it may. */
export function releaseVaultRefusal(path, home = homedir()) {
  const relation = releaseVaultRelation(path, home);
  if (!relation) return null;
  const where = { is: 'is', inside: 'is inside', contains: 'holds' }[relation];
  return `${path} (${canonicalPath(path)}) ${where} the release vault ${releaseVaultPath(home)}`;
}
