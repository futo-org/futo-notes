// The futo-notes-server binary every sync harness runs against — ONE owner.
//
// The server is a separate repo that was rewritten in Go (2026-09-01); before
// that it was TypeScript run with `bun src/index.ts`. Several launchers had that
// command baked in (the cross-platform harness, `just qa-server`, a standalone
// start script, and CI), so the rewrite broke all of them at once
// and every MR pipeline's sync jobs went red. They now all ask this module
// where the binary is.
//
// Resolution order:
//   1. $FUTO_NOTES_E2EE_SERVER_BIN — an already-built server (CI resolves once
//      and exports it, so parallel jobs share one download).
//   2. $FUTO_NOTES_E2EE_SERVER_REPO — a futo-notes-server checkout, compiled
//      with `go build`. This is how you test an unreleased server change.
//   3. The pinned release from scripts/sync-server-pin.json, downloaded from
//      the project's public package registry and checked against the sha256
//      pinned there — not one fetched alongside it, so a rebuilt or tampered
//      asset fails instead of quietly changing what the suite tested.
//
// Downloads are cached per version under ~/.cache/futo-notes/sync-server, so
// only the first run on a machine pays for it (~15 MB, about a second).
//
// The self-hosted server runs in one of two modes (`SERVER_MODES` below):
// password or dev.
//
// The HOSTED service is a different set of binaries — `api`, `storage` and
// `mock-oidc` — run by the test-stack bundle futo-notes-server releases beside
// them: scripts/lib/hosted-stack.mjs.
//
// CLI: `node scripts/lib/sync-server.mjs path`     prints the binary path
//      `node scripts/lib/sync-server.mjs version`  prints the pinned version
//      `node scripts/lib/sync-server.mjs refresh`  prints an updated pin block

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { formatSpawnFailure } from './spawn-result.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));

/** @type {{version: string, packageUrl: string, binaries: Record<string, {asset: string, sha256: string}>, hosted: {version: string | null, packageUrl: string, bundle: {asset: string, sha256: string} | null, binaries: Record<string, Record<'api' | 'storage' | 'mockOidc', {asset: string, sha256: string}>>}}} */
export const SERVER_PIN = JSON.parse(
  readFileSync(join(HERE, '..', 'sync-server-pin.json'), 'utf8'),
);

/** The release tag the harness is pinned to, e.g. "v0.7.0". */
export const PINNED_SERVER_VERSION = SERVER_PIN.version;

/** The password every harness-started server accepts. */
export const SERVER_PASSWORD = 'testing123';

export function cacheRoot() {
  if (process.env.FUTO_NOTES_SERVER_CACHE) return resolve(process.env.FUTO_NOTES_SERVER_CACHE);
  const base = process.env.XDG_CACHE_HOME || join(homedir(), '.cache');
  return join(base, 'futo-notes', 'sync-server');
}

function binaryName() {
  return process.platform === 'win32' ? 'futo-notes-server.exe' : 'futo-notes-server';
}

/**
 * Resolve the sync server binary, downloading the pinned release on first use.
 *
 * `expectedVersion` is the tag the binary should report at `GET /` — null when
 * the caller pointed us at their own build, which carries no release stamp.
 *
 * @returns {Promise<{path: string, expectedVersion: string | null, source: string}>}
 */
export async function syncServerBinary() {
  const override = process.env.FUTO_NOTES_E2EE_SERVER_BIN;
  if (override) {
    const path = resolve(override);
    if (!existsSync(path)) {
      throw new Error(`FUTO_NOTES_E2EE_SERVER_BIN points at ${path}, which does not exist.`);
    }
    return { path, expectedVersion: null, source: 'FUTO_NOTES_E2EE_SERVER_BIN' };
  }

  const repo = process.env.FUTO_NOTES_E2EE_SERVER_REPO;
  if (repo) return { ...buildFromCheckout(resolve(repo)), expectedVersion: null };

  return { ...(await downloadPinned()), expectedVersion: PINNED_SERVER_VERSION };
}

/**
 * The two shapes a harness-started self-hosted server comes in.
 *
 *   password — `AUTH_MODE=password`, one shared password. The cross-platform
 *              suite wants this.
 *   dev      — `AUTH_MODE=dev`, one fixed identity (`local@futo-notes.local`),
 *              no password. The Rust `server_integration` suite asserts
 *              `auth_mode == "dev"` and posts to `/api/auth/dev/login`.
 *
 * Hosted sync is not a mode of this binary: see `startHostedStack`.
 */
export const SERVER_MODES = ['password', 'dev'];

/**
 * What a running server in each mode reports as `auth_mode` at `GET /`.
 *
 * Next to `SERVER_MODES` on purpose: a launcher asserts the mode it asked for
 * is the mode it got, and a new mode without an entry here would make that
 * assertion compare against `undefined`.
 */
export const REPORTED_AUTH_MODE = { password: 'password', dev: 'dev' };

/**
 * Environment for a server with its own SQLite database and blob directory
 * under `dataDir`. Every harness gets a private database this way, so nothing
 * has to reset shared tables between runs.
 *
 * Returns a PATCH, not a whole environment — pass it through
 * `serverProcessEnv` to get what the child process should actually see.
 *
 * @param {{port: number, dataDir: string, mode?: string, password?: string}} options
 */
export function syncServerEnv({ port, dataDir, mode = 'password', password = SERVER_PASSWORD }) {
  if (!SERVER_MODES.includes(mode)) {
    throw new Error(`Unknown sync server mode '${mode}'. Supported: ${SERVER_MODES.join(', ')}.`);
  }
  const blobDir = join(dataDir, 'blobs');
  mkdirSync(blobDir, { recursive: true });
  const base = {
    PORT: String(port),
    BLOB_DIR: blobDir,
    DATABASE_URL: `sqlite:${join(dataDir, 'notes.db')}`,
  };
  if (mode === 'dev') return { ...base, AUTH_MODE: 'dev' };
  return { ...base, AUTH_MODE: 'password', FUTO_NOTES_PASSWORD: password };
}

/**
 * The environment a server child process gets: this process's, with `patch`
 * applied and every key `patch` maps to `undefined` REMOVED.
 *
 * Node keeps a key whose value is the string `"undefined"` and the server
 * reads that as set, so deleting is the only thing that clears an inherited
 * variable.
 *
 * @param {Record<string, string | undefined>} patch
 */
export function serverProcessEnv(patch) {
  const env = { ...process.env };
  for (const [name, value] of Object.entries(patch)) {
    if (value === undefined) delete env[name];
    else env[name] = value;
  }
  return env;
}

/**
 * The version a running server reports at `GET /`. The harness compares it with
 * `expectedVersion` so a run can never quietly happen against some other
 * server that won the port (M11: assert the thing the job exists to prove).
 *
 * @param {string} baseUrl
 */
export async function reportedServerVersion(baseUrl) {
  return (await serverCapabilities(baseUrl)).version;
}

/**
 * The capability document a running server serves at `GET /` — the one place
 * it says its version and its auth mode.
 *
 * @param {string} baseUrl
 */
export async function serverCapabilities(baseUrl) {
  const response = await fetch(baseUrl.replace(/\/$/, '') + '/');
  if (!response.ok) throw new Error(`capability probe returned HTTP ${response.status}`);
  return await response.json();
}

// ── Sources ─────────────────────────────────────────────────────────

function buildFromCheckout(repo) {
  if (!existsSync(join(repo, 'go.mod'))) {
    throw new Error(
      `FUTO_NOTES_E2EE_SERVER_REPO points at ${repo}, which has no go.mod.\n` +
        `futo-notes-server is a Go project since 2026-09-01 — an older TypeScript checkout ` +
        `cannot be used. Unset the variable to run the pinned ${PINNED_SERVER_VERSION} release instead.`,
    );
  }
  // Build outside the checkout: it is somebody's working tree, not ours to dirty.
  const out = join(cacheRoot(), 'local', binaryName());
  mkdirSync(dirname(out), { recursive: true });
  const build = spawnSync('go', ['build', '-o', out, './cmd/server'], {
    cwd: repo,
    encoding: 'utf8',
    env: { ...process.env, GOTOOLCHAIN: process.env.GOTOOLCHAIN || 'auto' },
  });
  if (build.error?.code === 'ENOENT') {
    throw new Error(
      `Building ${repo} needs the Go toolchain, which is not on PATH.\n` +
        `Install Go, or unset FUTO_NOTES_E2EE_SERVER_REPO to download the pinned ` +
        `${PINNED_SERVER_VERSION} release instead.`,
    );
  }
  if (build.status !== 0) {
    throw new Error(`go build failed in ${repo}: ${formatSpawnFailure(build, 'go')}`);
  }
  return { path: out, source: `go build (${repo})` };
}

async function downloadPinned() {
  const key = `${process.platform}-${process.arch}`;
  const entry = SERVER_PIN.binaries[key];
  if (!entry) {
    throw new Error(
      `No pinned futo-notes-server build for ${key}. Supported: ` +
        `${Object.keys(SERVER_PIN.binaries).join(', ')}. Build the server yourself and point ` +
        `FUTO_NOTES_E2EE_SERVER_BIN at it.`,
    );
  }
  const dir = join(cacheRoot(), SERVER_PIN.version);
  const path = join(dir, binaryName());
  if (existsSync(path)) return { path, source: `cached ${SERVER_PIN.version}` };
  await downloadChecked(`${SERVER_PIN.packageUrl}/${SERVER_PIN.version}`, entry, path, 0o755);
  return { path, source: `downloaded ${SERVER_PIN.version}` };
}

/**
 * Downloads `entry.asset` from `base` to `path`, refusing anything whose
 * sha256 is not the pinned one — not one fetched alongside it, so a rebuilt or
 * tampered asset fails instead of quietly changing what the suite tested.
 */
export async function downloadChecked(base, entry, path, mode) {
  const url = `${base}/${entry.asset}`;
  const response = await fetch(url).catch((err) => {
    throw new Error(`Downloading ${url} failed: ${err.message}`);
  });
  if (!response.ok) {
    throw new Error(`Downloading ${url} returned HTTP ${response.status} ${response.statusText}`);
  }
  const bytes = Buffer.from(await response.arrayBuffer());

  const actual = createHash('sha256').update(bytes).digest('hex');
  if (actual !== entry.sha256) {
    throw new Error(
      `Checksum mismatch for ${entry.asset}\n  expected ${entry.sha256}\n  got      ${actual}\n` +
        `Refusing to run a server this repo did not pin (scripts/sync-server-pin.json).`,
    );
  }

  // Write beside the target and rename, so a second worktree downloading the
  // same version concurrently can never see a half-written file.
  mkdirSync(dirname(path), { recursive: true });
  const staging = `${path}.${process.pid}.part`;
  try {
    writeFileSync(staging, bytes);
    chmodSync(staging, mode);
    renameSync(staging, path);
  } catch (err) {
    rmSync(staging, { force: true });
    throw err;
  }
}

// ── Pin maintenance ─────────────────────────────────────────────────

/** Print a pin block for the newest published release, for a copy-paste bump. */
async function refresh() {
  const api = SERVER_PIN.packageUrl.replace(/\/packages\/generic\/.*$/, '');
  const packages = await (await fetch(`${api}/packages?per_page=100`)).json();
  const releases = packages
    .filter((pkg) => pkg.name === 'futo-notes-server')
    .sort((a, b) => compareVersions(a.version, b.version));
  const newest = releases.at(-1);
  if (!newest) throw new Error(`No futo-notes-server packages found at ${api}/packages`);

  const files = await (await fetch(`${api}/packages/${newest.id}/package_files`)).json();
  const platforms = {
    'linux-x64': '_linux_amd64',
    'linux-arm64': '_linux_arm64',
    'darwin-x64': '_darwin_amd64',
    'darwin-arm64': '_darwin_arm64',
    'win32-x64': '_windows_amd64.exe',
  };
  const binaries = {};
  for (const [key, suffix] of Object.entries(platforms)) {
    const file = files.find((f) => f.file_name.endsWith(suffix));
    if (!file) throw new Error(`${newest.version} publishes no ${suffix} binary`);
    binaries[key] = { asset: file.file_name, sha256: file.file_sha256 };
  }
  console.log(
    JSON.stringify(
      {
        version: newest.version,
        packageUrl: SERVER_PIN.packageUrl,
        binaries,
        // Its own package with its own versions: bumped by hand until a
        // release exists to read sha256s from.
        hosted: SERVER_PIN.hosted,
      },
      null,
      2,
    ),
  );
  if (newest.version === SERVER_PIN.version) console.error(`(already pinned to ${newest.version})`);
}

function compareVersions(a, b) {
  const parts = (v) => v.replace(/^v/, '').split('.').map(Number);
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
  }
  return 0;
}

if (import.meta.main) {
  const command = process.argv[2] || 'path';
  try {
    if (command === 'version') console.log(PINNED_SERVER_VERSION);
    else if (command === 'refresh') await refresh();
    else if (command === 'path') console.log((await syncServerBinary()).path);
    else {
      console.error('usage: node scripts/lib/sync-server.mjs [path|version|refresh]');
      process.exit(2);
    }
  } catch (err) {
    console.error(err.message);
    process.exit(1);
  }
}
