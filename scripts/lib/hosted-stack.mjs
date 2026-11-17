// The hosted test stack every hosted harness runs against — ONE owner.
//
// futo-notes-server releases the hosted service as `api`, `storage` and
// `mock-oidc` binaries plus a bundle that runs them against Postgres and MinIO
// in Docker (its docs/Hosted test stack.md). `startHostedStack` runs that
// bundle's `up`/`down`; where the bundle comes from is `hostedStackSource`. The
// pin lives beside the self-hosted server's, under `hosted` in
// scripts/sync-server-pin.json, and downloads share its checksum discipline
// (scripts/lib/sync-server.mjs).
//
// CLI: `node scripts/lib/hosted-stack.mjs source`  says where a stack would come from
//      `node scripts/lib/hosted-stack.mjs up`      starts this worktree's stack and
//                                                  prints its HOSTED_STACK_* lines
//      `node scripts/lib/hosted-stack.mjs down`    stops it

import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { hostedStackPorts } from './slot.mjs';
import { formatSpawnFailure } from './spawn-result.mjs';
import { SERVER_PIN, cacheRoot, downloadChecked } from './sync-server.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');

/** The hosted release the harness is pinned to, or `null` before there is one. */
export const HOSTED_PIN = SERVER_PIN.hosted;

/** A release's per-platform suffix, as futo-notes-server names its assets. */
const RELEASE_PLATFORMS = {
  'linux-x64': 'linux_amd64',
  'linux-arm64': 'linux_arm64',
  'darwin-x64': 'darwin_amd64',
  'darwin-arm64': 'darwin_arm64',
  'win32-x64': 'windows_amd64',
};

/**
 * Where a hosted stack for this run would come from, without starting or
 * downloading anything — so a harness can say why its hosted scenarios skip.
 *
 * In order:
 *   1. `HOSTED_STACK_API_URL` and `HOSTED_STACK_ISSUER` already set: a stack
 *      somebody started (`hosted-stack.sh up`, `hosted-up` below) is adopted
 *      as it is, and nothing here starts or stops it.
 *   2. `FUTO_NOTES_HOSTED_STACK_DIST`: the `hosted/` directory
 *      `scripts/build-release.sh` writes in a futo-notes-server checkout —
 *      how to test against a server that has no release yet:
 *        FUTO_RELEASE_HOST_ONLY=1 FUTO_RELEASE_DIR=/tmp/dist scripts/build-release.sh dev
 *        FUTO_NOTES_HOSTED_STACK_DIST=/tmp/dist/hosted just test-cross-platform
 *   3. The release pinned under `hosted` in scripts/sync-server-pin.json.
 *
 * @returns {{available: boolean, kind?: 'adopted' | 'local' | 'pinned', why: string}}
 */
export function hostedStackSource() {
  if (process.env.HOSTED_STACK_API_URL && process.env.HOSTED_STACK_ISSUER) {
    return {
      available: true,
      kind: 'adopted',
      why: `the running stack at ${process.env.HOSTED_STACK_API_URL}`,
    };
  }
  if (process.platform === 'win32') {
    return { available: false, why: 'the hosted stack bundle runs on Linux and macOS only' };
  }
  const dist = process.env.FUTO_NOTES_HOSTED_STACK_DIST;
  if (dist) {
    return { available: true, kind: 'local', why: `FUTO_NOTES_HOSTED_STACK_DIST=${dist}` };
  }
  if (HOSTED_PIN?.version) {
    return {
      available: true,
      kind: 'pinned',
      why: `the pinned futo-notes-hosted ${HOSTED_PIN.version} release`,
    };
  }
  return {
    available: false,
    why:
      'no futo-notes-hosted release is pinned yet ("hosted.version": null in ' +
      'scripts/sync-server-pin.json); set FUTO_NOTES_HOSTED_STACK_DIST to a local build, ' +
      'or HOSTED_STACK_API_URL and HOSTED_STACK_ISSUER to a running stack',
  };
}

/** The bundle's launcher and the three binaries it runs, from a local build. */
function localHostedRelease(dist) {
  const dir = resolve(dist);
  const checksums = readdirSync(dir).find((name) =>
    /^futo-notes-hosted_.+_checksums\.txt$/.test(name),
  );
  if (!checksums) {
    throw new Error(
      `${dir} has no futo-notes-hosted_<version>_checksums.txt; point ` +
        `FUTO_NOTES_HOSTED_STACK_DIST at the hosted/ directory build-release.sh wrote.`,
    );
  }
  const version = checksums.replace(/^futo-notes-hosted_/, '').replace(/_checksums\.txt$/, '');
  // Every listed file must match, so a half-rebuilt directory is refused
  // rather than run with one stale binary.
  for (const line of readFileSync(join(dir, checksums), 'utf8').split('\n')) {
    const [sha256, name] = line.trim().split(/\s+/);
    if (!sha256 || !name) continue;
    const actual = createHash('sha256')
      .update(readFileSync(join(dir, name)))
      .digest('hex');
    if (actual !== sha256) throw new Error(`${join(dir, name)} does not match ${checksums}`);
  }
  const suffix = RELEASE_PLATFORMS[`${process.platform}-${process.arch}`];
  const bin = (name) => {
    const path = join(dir, `futo-notes-${name}_${version}_${suffix}`);
    if (!existsSync(path)) throw new Error(`${dir} has no ${name} binary for this machine`);
    return path;
  };
  return {
    version,
    source: `local build ${version} (${dir})`,
    bundle: join(dir, `futo-notes-hosted-stack_${version}.tar.gz`),
    bins: { api: bin('api'), storage: bin('storage'), mockOidc: bin('mock-oidc') },
  };
}

/** The same four files from the pinned release, downloaded once and cached. */
async function pinnedHostedRelease() {
  const key = `${process.platform}-${process.arch}`;
  const entries = HOSTED_PIN.binaries[key];
  if (!entries) throw new Error(`No pinned futo-notes-hosted build for ${key}.`);
  const dir = join(cacheRoot(), 'hosted', HOSTED_PIN.version);
  const base = `${HOSTED_PIN.packageUrl}/${HOSTED_PIN.version}`;
  const fetchOne = async (entry, mode) => {
    const path = join(dir, entry.asset);
    if (!existsSync(path)) await downloadChecked(base, entry, path, mode);
    return path;
  };
  return {
    version: HOSTED_PIN.version,
    source: `futo-notes-hosted ${HOSTED_PIN.version}`,
    bundle: await fetchOne(HOSTED_PIN.bundle, 0o644),
    bins: {
      api: await fetchOne(entries.api, 0o755),
      storage: await fetchOne(entries.storage, 0o755),
      mockOidc: await fetchOne(entries.mockOidc, 0o755),
    },
  };
}

/** Unpacks the bundle once per version, beside the downloads. */
function unpackedLauncher(release) {
  const dir = join(cacheRoot(), 'hosted', `${release.version}-bundle`);
  const launcher = join(dir, 'futo-notes-hosted-stack', 'hosted-stack.sh');
  if (existsSync(launcher) && release.source.startsWith('futo-notes-hosted')) return launcher;
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const untar = spawnSync('tar', ['-xzf', release.bundle, '-C', dir], { encoding: 'utf8' });
  if (untar.status !== 0) {
    throw new Error(`unpacking ${release.bundle}: ${formatSpawnFailure(untar, 'tar')}`);
  }
  return launcher;
}

/**
 * The stack's settings for this worktree: its own Compose project, state
 * directory and slot-derived ports (scripts/lib/slot.mjs), so two worktrees'
 * stacks never meet. A `HOSTED_STACK_*` variable already set wins, which is
 * how a run is pinned to ports it was given.
 */
function hostedStackEnv(root, release) {
  const ports = hostedStackPorts(root);
  const own = {
    HOSTED_STACK_PROJECT: `futo-notes-wt${ports.slot}`,
    HOSTED_STACK_DIR: join(tmpdir(), `futo-notes-hosted-stack-wt${ports.slot}`),
    HOSTED_STACK_API_PORT: String(ports.api),
    HOSTED_STACK_STORAGE_PORT: String(ports.storage),
    HOSTED_STACK_OIDC_PORT: String(ports.oidc),
    HOSTED_STACK_POSTGRES_PORT: String(ports.postgres),
    HOSTED_STACK_MINIO_PORT: String(ports.minio),
  };
  const env = { ...process.env };
  for (const [name, value] of Object.entries(own)) env[name] ??= value;
  if (release) {
    env.HOSTED_STACK_API_BIN = release.bins.api;
    env.HOSTED_STACK_STORAGE_BIN = release.bins.storage;
    env.HOSTED_STACK_MOCK_OIDC_BIN = release.bins.mockOidc;
  }
  return env;
}

/** Runs the launcher, answering its stdout; its progress goes to `log`. */
function runLauncher(launcher, command, env, log) {
  return new Promise((resolvePromise, reject) => {
    const proc = spawn('bash', [launcher, command], { env, stdio: ['ignore', 'pipe', 'pipe'] });
    let stdout = '';
    proc.stdout.on('data', (chunk) => (stdout += chunk));
    proc.stderr.on('data', (chunk) => log(String(chunk).trimEnd()));
    proc.on('error', reject);
    proc.on('close', (code) =>
      code === 0
        ? resolvePromise(stdout)
        : reject(new Error(`hosted-stack.sh ${command} exited ${code}`)),
    );
  });
}

function parseStackEnv(stdout) {
  const values = Object.fromEntries(
    stdout
      .split('\n')
      .map((line) => line.trim().match(/^(HOSTED_STACK_[A-Z_]+)=(.*)$/))
      .filter(Boolean)
      .map(([, name, value]) => [name, value]),
  );
  if (!values.HOSTED_STACK_API_URL || !values.HOSTED_STACK_ISSUER) {
    throw new Error(`hosted-stack.sh printed no HOSTED_STACK_API_URL/ISSUER:\n${stdout}`);
  }
  return values;
}

/**
 * Starts this worktree's hosted test stack — Postgres and MinIO in Docker, the
 * released `api`, `storage` (three regions) and `mock-oidc` on this machine —
 * and answers once every service is up. Adopts a running stack instead when
 * `hostedStackSource()` says so; `stop()` then leaves it running.
 *
 * Every new `sub` signed in through mock-oidc is a new account, so one stack
 * serves a whole run: scenarios sign in as their own `sub`, not on a fresh
 * server.
 *
 * @param {string} root the worktree
 * @param {{log?: (line: string) => void}} [options]
 * @returns {Promise<{apiUrl: string, issuer: string, source: string, env: Record<string, string>, stop: () => Promise<void>}>}
 */
export async function startHostedStack(root, { log = () => {} } = {}) {
  const source = hostedStackSource();
  if (!source.available) throw new Error(`no hosted test stack: ${source.why}`);
  if (source.kind === 'adopted') {
    return {
      apiUrl: process.env.HOSTED_STACK_API_URL.replace(/\/$/, ''),
      issuer: process.env.HOSTED_STACK_ISSUER.replace(/\/$/, ''),
      source: source.why,
      env: {},
      stop: async () => {},
    };
  }
  const release =
    source.kind === 'local'
      ? localHostedRelease(process.env.FUTO_NOTES_HOSTED_STACK_DIST)
      : await pinnedHostedRelease();
  const launcher = unpackedLauncher(release);
  const env = hostedStackEnv(root, release);
  const values = parseStackEnv(await runLauncher(launcher, 'up', env, log));
  return {
    apiUrl: values.HOSTED_STACK_API_URL,
    issuer: values.HOSTED_STACK_ISSUER,
    source: release.source,
    env: values,
    stop: () => runLauncher(launcher, 'down', env, log).then(() => {}),
  };
}

if (import.meta.main) {
  const command = process.argv[2] || 'source';
  const log = (line) => console.error(line);
  try {
    if (command === 'source') {
      const { available, why } = hostedStackSource();
      console.log(`${available} (${why})`);
    } else if (command === 'up') {
      const stack = await startHostedStack(ROOT, { log });
      for (const [name, value] of Object.entries(stack.env)) console.log(`${name}=${value}`);
    } else if (command === 'down') {
      const source = hostedStackSource();
      if (source.kind === 'adopted') throw new Error('refusing to stop a stack this did not start');
      if (!source.available) throw new Error(`no hosted test stack: ${source.why}`);
      const release =
        source.kind === 'local'
          ? localHostedRelease(process.env.FUTO_NOTES_HOSTED_STACK_DIST)
          : await pinnedHostedRelease();
      await runLauncher(unpackedLauncher(release), 'down', hostedStackEnv(ROOT, release), log);
    } else {
      console.error('usage: node scripts/lib/hosted-stack.mjs [source|up|down]');
      process.exit(2);
    }
  } catch (err) {
    console.error(err.message);
    process.exit(1);
  }
}
