import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { once } from 'node:events';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { afterEach, expect, it } from 'vitest';
import { parseIosRemoteArgs } from './ios-remote.mjs';
import { bootstrapScript, macEnvironment, runScript, shellPath } from './ios-remote/scripts.mjs';

const dirs = [];
afterEach(() => {
  for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true });
});
it('exposes remote iOS help without network or device setup', () => {
  const result = spawnSync('just', ['ios-remote', '--help'], { encoding: 'utf8' });
  expect(result.status, result.stderr).toBe(0);
  expect(result.stdout).toContain('test-ios-native-ui');
});

it('keeps suite names literal and rejects unsupported recipes before networking', () => {
  const parsed = parseIosRemoteArgs(
    ['--host', 'example.test', 'test-ios-native-ui', 'Class/test with spaces', '$(not-code)'],
    {},
  );
  expect(parsed.recipeArgs).toEqual(['Class/test with spaces', '$(not-code)']);
  expect(() => parseIosRemoteArgs(['deploy-ios'], {})).toThrow('Choose a native');
  expect(() => parseIosRemoteArgs(['--host'], {})).toThrow('Invalid option');
});
it('does not execute configured path punctuation in a shell', () => {
  const dir = mkdtempSync(path.join(tmpdir(), 'ios-remote-quote-'));
  dirs.push(dir);
  const value = `${dir}/two words $(touch escaped) ' literal`;
  const result = spawnSync(
    'bash',
    ['-c', `configured=${shellPath(value)}\nprintf '%s' "$configured"`],
    { cwd: dir, encoding: 'utf8' },
  );
  expect(result.status, result.stderr).toBe(0);
  expect(result.stdout).toBe(value);
});
it.each([
  '.local/share/fnm/node-versions/v22.23.5/installation/bin',
  'Library/Application Support/fnm/node-versions/v22.23.5/installation/bin',
  '.nvm/versions/node/v22.23.5/bin',
])('finds the pinned Mac Node under %s without a shell profile', (layout) => {
  const home = mkdtempSync(path.join(tmpdir(), 'ios-remote-node-'));
  dirs.push(home);
  const bin = path.join(home, layout);
  mkdirSync(bin, { recursive: true });
  writeFileSync(path.join(bin, 'node'), '#!/bin/sh\necho v22.23.5\n', { mode: 0o755 });
  const result = spawnSync('/bin/bash', ['-c', `${macEnvironment('22.23.5')}command -v node`], {
    encoding: 'utf8',
    env: { HOME: home, PATH: '/nonexistent' },
  });
  expect(result.status, result.stderr).toBe(0);
  expect(result.stdout.trim()).toBe(path.join(bin, 'node'));
});

it('generates parseable bootstrap code with all request values quoted', () => {
  const script = bootstrapScript({
    pin: '22.23.1',
    repo: "$HOME/a ' repository",
    id: 'abc123',
    sha: 'a'.repeat(40),
    digest: 'b'.repeat(64),
    runDir: "/tmp/a ' run",
    remoteDir: '/tmp/remote space',
    bundle: true,
    minFreeGiB: '2',
  });
  // --share-slot: this checkout's name is derived from the local worktree, so
  // `just wt new` must not refuse it over a slot clash it cannot rename away.
  expect(script).toContain('--no-install --no-target --share-slot');
  const result = spawnSync('bash', ['-n'], { input: script, encoding: 'utf8' });
  expect(result.status, result.stderr).toBe(0);
});

it('forwards native options as distinct literal environment values', () => {
  const script = bootstrapScript({
    pin: '22.23.1',
    repo: '/tmp/repo',
    id: 'abc',
    sha: 'a'.repeat(40),
    digest: 'b'.repeat(64),
    runDir: '/tmp/run',
    remoteDir: '/tmp/remote',
    bundle: false,
    minFreeGiB: '2',
    forwarded: { IOS_TEXT_INPUT: 'softwareKeyboard', IOS_STORY_FILTER: 'self link $literal' },
  });
  const prefix = script.slice(0, script.indexOf('\ncleanup()'));
  const result = spawnSync(
    'bash',
    ['-c', prefix + `\nprintf '%s|%s' "$IOS_TEXT_INPUT" "$IOS_STORY_FILTER"`],
    { encoding: 'utf8' },
  );
  expect(result.status, result.stderr).toBe(0);
  expect(result.stdout).toBe('softwareKeyboard|self link $literal');
});

it.each([0, 65])(
  'keeps test exit %s meaningful when bootstrap cleanup finds unknown data',
  (testExit) => {
    const dir = mkdtempSync(path.join(tmpdir(), 'ios-remote-cleanup-'));
    dirs.push(dir);
    writeFileSync(path.join(dir, 'unrelated.data'), 'preserve');
    writeFileSync(path.join(dir, 'source.tar.gz'), 'owned artifact');
    const script = bootstrapScript({
      pin: '22.23.1',
      repo: '/tmp/repo',
      id: 'abc',
      sha: 'a'.repeat(40),
      digest: 'b'.repeat(64),
      runDir: dir,
      remoteDir: '/tmp/remote',
      bundle: false,
      minFreeGiB: '2',
    });
    const prefix = script.slice(0, script.indexOf('[ "$(shasum'));
    const result = spawnSync('bash', ['-c', prefix + `\nexit ${testExit}`], { encoding: 'utf8' });
    expect(result.status).toBe(testExit || 1);
    expect(existsSync(path.join(dir, 'unrelated.data'))).toBe(true);
    expect(existsSync(path.join(dir, 'source.tar.gz'))).toBe(false);
  },
);

it.each([
  ['test-ios-native', 'qa-release ios'],
  ['ios-preview', 'qa-release ios --shutdown'],
])('releases a partially acquired simulator claim when %s boot/setup fails', (recipe, release) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'ios-remote-claim-'));
  dirs.push(dir);
  const bin = path.join(dir, 'bin');
  mkdirSync(bin);
  const trace = path.join(dir, 'claim.trace');
  writeFileSync(
    path.join(bin, 'just'),
    '#!/bin/sh\nprintf "%s\\n" "$*" >> "$CLAIM_TRACE"\ncase "$1" in qa-claim) exit 42 ;; qa-release) exit 0 ;; *) exit 99 ;; esac\n',
    { mode: 0o755 },
  );
  const generated = runScript({ sha: 'a'.repeat(40), id: 'abc', digest: 'b'.repeat(64) });
  const tail = generated.slice(generated.indexOf('CLAIMED=0'));
  const result = spawnSync('bash', ['-c', `set -euo pipefail\nRECIPE=${recipe}\n` + tail], {
    encoding: 'utf8',
    env: { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}`, CLAIM_TRACE: trace },
  });
  expect(result.status, result.stderr).toBe(42);
  expect(readFileSync(trace, 'utf8').trim().split('\n')).toEqual(['qa-claim ios', release]);
});

it.each(['same', 'changed', 'missing', 'failed'])(
  'refreshes dependencies after source application (%s installed lock)',
  (state) => {
    const dir = mkdtempSync(path.join(tmpdir(), 'ios-remote-deps-'));
    dirs.push(dir);
    mkdirSync(path.join(dir, 'node_modules/.pnpm'), { recursive: true });
    writeFileSync(path.join(dir, 'pnpm-lock.yaml'), 'current');
    if (state !== 'missing')
      writeFileSync(
        path.join(dir, 'node_modules/.pnpm/lock.yaml'),
        state === 'same' ? 'current' : 'old',
      );
    const generated = runScript({ sha: 'a'.repeat(40), id: 'abc', digest: 'b'.repeat(64) });
    const refresh = generated.slice(generated.indexOf('echo '), generated.indexOf('CLAIMED=0'));
    const result = spawnSync(
      'bash',
      [
        '-euc',
        `
      pnpm() { echo "pnpm $*"; return ${state === 'failed' ? 42 : 0}; }
      node() { echo "node $*"; }
      just() { echo "just $*"; }
      ${refresh}
    `,
      ],
      { cwd: dir, encoding: 'utf8' },
    );
    expect(result.status, result.stderr).toBe(state === 'failed' ? 42 : 0);
    expect(result.stdout.includes('pnpm install --frozen-lockfile')).toBe(state !== 'same');
    expect(result.stdout.includes('node scripts/check-node-modules.mjs')).toBe(state !== 'failed');
  },
);

it('requires an explicit Mac for preview startup and accepts headless mode', () => {
  expect(() => parseIosRemoteArgs([], {}, true)).toThrow('Set FUTO_IOS_REMOTE_HOST');
  expect(parseIosRemoteArgs(['--host', 'my-mac', '--headless'], {}, true)).toMatchObject({
    host: 'my-mac',
    recipe: 'ios-preview',
    headless: true,
    recipeArgs: [],
  });
});

it('routes a remote Puppet session without falling back to local device discovery', () => {
  const result = spawnSync('just', ['puppet', 'look'], {
    env: {
      ...process.env,
      FUTO_PUPPET_TARGET: 'ios',
      FUTO_PUPPET_SESSION: 'aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa',
    },
    encoding: 'utf8',
  });
  expect(result.status).toBe(1);
  expect(result.stderr).toContain('No active iOS preview with that ID');
});

it.each(['EOF', 'heartbeat timeout'])('stops the preview runner on %s', async (condition) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'ios-preview-eof-'));
  dirs.push(dir);
  writeFileSync(
    path.join(dir, 'session.py'),
    `
import signal
import sys
signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
print("ready", flush=True)
signal.pause()
`,
  );
  const script = bootstrapScript({
    pin: '22.23.5',
    repo: '/repo',
    id: 'abc',
    sha: 'a'.repeat(40),
    digest: 'b'.repeat(64),
    runDir: dir,
    remoteDir: dir,
    minFreeGiB: '2',
  });
  const runner = script
    .slice(script.indexOf("RUNNER_PID=''"))
    .replace('read -r -t 45', 'read -r -t 1');
  const child = spawn('bash', ['-c', runner, 'test', 'ios-preview'], {
    env: { ...process.env, RUN_DIR: dir, REMOTE_DIR: dir },
    timeout: 4000,
  });
  const exited = once(child, 'close');
  const [ready] = await once(child.stdout, 'data');
  expect(ready.toString().trim()).toBe('ready');
  if (condition === 'EOF') child.stdin.end();
  else child.stdin.write('alive\n');
  await expect(exited).resolves.toEqual([143, null]);
});
