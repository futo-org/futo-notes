// The release vault (`futo-notes` in the Documents folder, the release app's default root, or
// the folder it was pointed at: apps/tauri/src-tauri/src/vault_location.rs) holds a person's
// real notes, and nothing a dev launch or a story harness does may reach it (AGENTS.md M3). A
// path is compared by what it names on disk, not by its spelling: a symlink, a `..`, a doubled
// slash or another letter case on a case-insensitive disk all name the same folder, and a
// string comparison let each one through. Used by scripts/tauri-dev.mjs, scripts/qa-target.mjs
// and tests/lib/desktop-editor-story.mjs.
import { spawnSync } from 'node:child_process';
import { readFileSync, realpathSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, isAbsolute, join, posix, resolve, win32 } from 'node:path';

/** The release vault for `home`: `~/Documents/futo-notes`. */
export function releaseVaultPath(home = homedir()) {
  return join(home, 'Documents', 'futo-notes');
}

/** The release app's bundle identifier: Tauri's app_data_dir() is named for it. */
const RELEASE_IDENTIFIER = 'com.futo.notes';

/**
 * Every folder the release app of `home` may take for its vault, found as
 * apps/tauri/src-tauri/src/vault_location.rs `root` finds it: the folder the person picked
 * (`notes-dir-override.json` in its app_data_dir()), and `futo-notes` in Tauri's
 * document_dir() or, where there is none, in its app_data_dir(). Both of the last two are
 * listed whichever the app would take, and so is `~/Documents/futo-notes`: a guard may refuse
 * too much, never too little.
 *
 * Throws when the OS will not say where one of them is (Windows' Documents known folder),
 * so a caller refuses rather than guesses. `options` are for tests.
 */
export function releaseVaultPaths(home = homedir(), options = {}) {
  const platform = options.platform ?? process.platform;
  const real = home === homedir();
  const env = options.env ?? (real ? process.env : {});
  const { documents, appData } = releaseFolders(home, platform, env, real, options);
  const paths = [releaseVaultPath(home)];
  const join = platform === 'win32' ? win32.join : posix.join;
  if (documents) paths.push(join(documents, 'futo-notes'));
  paths.push(join(appData, 'futo-notes'));
  const picked = pickedVault(join(appData, 'notes-dir-override.json'));
  if (picked) paths.push(picked);
  return [...new Set(paths)];
}

/** Tauri's document_dir() (null where it has none) and app_data_dir() for the release app. */
function releaseFolders(home, platform, env, real, options) {
  if (platform === 'win32') {
    // Both are known folders a policy or OneDrive can move off the profile: asked of Windows
    // for this user, never guessed from the profile path.
    const askDocuments =
      options.windowsDocuments ?? (real ? windowsDocuments : () => win32.join(home, 'Documents'));
    const documents = askDocuments();
    if (!documents) throw new Error('Windows did not say where the Documents folder is');
    const roaming = env.APPDATA ?? (real ? null : win32.join(home, 'AppData', 'Roaming'));
    if (!roaming) throw new Error('APPDATA is not set');
    return { documents, appData: win32.join(roaming, RELEASE_IDENTIFIER) };
  }
  if (platform === 'darwin') {
    return {
      documents: join(home, 'Documents'),
      appData: join(home, 'Library', 'Application Support', RELEASE_IDENTIFIER),
    };
  }
  // Linux, as the `dirs` crate reads it: user-dirs.dirs in the config folder (no
  // `xdg-user-dir` needed), the data folder for app_data_dir().
  const xdg = (name, fallback) => (isAbsolute(env[name] ?? '') ? env[name] : join(home, fallback));
  let userDirs = '';
  try {
    userDirs = readFileSync(join(xdg('XDG_CONFIG_HOME', '.config'), 'user-dirs.dirs'), 'utf8');
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  return {
    documents: documentsDirFromUserDirs(userDirs, home),
    appData: join(xdg('XDG_DATA_HOME', '.local/share'), RELEASE_IDENTIFIER),
  };
}

/**
 * XDG_DOCUMENTS_DIR from the text of user-dirs.dirs, read as the app's `dirs` crate reads it:
 * the first double-quoted `"$HOME/…"` or `"/…"` value, its backslash escapes undone; `"$HOME/"`
 * means none. null when there is none.
 */
export function documentsDirFromUserDirs(text, home) {
  for (const line of text.split('\n')) {
    const value = /^\s*XDG_DOCUMENTS_DIR\s*=\s*"(.*)"\s*$/.exec(line)?.[1];
    if (value === undefined || value === '$HOME/') continue;
    const unescape = (raw) => raw.replace(/\\(.)/g, '$1');
    if (value.startsWith('$HOME/')) return join(home, unescape(value.slice('$HOME/'.length)));
    if (value.startsWith('/')) return unescape(value);
  }
  return null;
}

/** The Documents known folder Windows names (what Tauri's document_dir() asks), or null. */
function windowsDocuments() {
  const asked = spawnSync(
    'powershell',
    ['-NoProfile', '-NonInteractive', '-Command', "[Environment]::GetFolderPath('MyDocuments')"],
    { encoding: 'utf8' },
  );
  return (asked.status === 0 && asked.stdout.trim()) || null;
}

/** The vault folder the release app was pointed at (vault_location.rs `read_override_file`),
 *  or null when it keeps its default. */
function pickedVault(overrideFile) {
  try {
    const notesDir = JSON.parse(readFileSync(overrideFile, 'utf8'))?.notesDir;
    return typeof notesDir === 'string' && notesDir ? notesDir : null;
  } catch {
    // Absent or unreadable as JSON: the app keeps its default too.
    return null;
  }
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
function relationTo(path, home, options) {
  const [own, ...above] = upwards(path).map(identity);
  for (const vaultPath of releaseVaultPaths(home, options)) {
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
export function releaseVaultRelation(path, home = homedir(), options = {}) {
  return relationTo(path, home, options)?.relation ?? null;
}

/** Why a dev app or a story must not use `path` as its vault, or null when it may. Where the
 *  release vault cannot be found, every path is refused. */
export function releaseVaultRefusal(path, home = homedir(), options = {}) {
  let found;
  try {
    found = relationTo(path, home, options);
  } catch (error) {
    return `${path} cannot be checked against the release vault: ${error.message}`;
  }
  if (!found) return null;
  const where = { is: 'is', inside: 'is inside', contains: 'holds' }[found.relation];
  return `${path} (${canonicalPath(path)}) ${where} the release vault ${found.vaultPath}`;
}
