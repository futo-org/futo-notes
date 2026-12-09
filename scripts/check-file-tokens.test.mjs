import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { ALLOWLIST, MAX_BYTES } from './check-file-tokens.mjs';

const GATE = join(dirname(fileURLToPath(import.meta.url)), 'check-file-tokens.mjs');

let repo;

function git(...args) {
  const result = spawnSync('git', args, { cwd: repo, encoding: 'utf8' });
  if (result.status !== 0) throw new Error(result.stderr);
}

function stage(name, content) {
  mkdirSync(dirname(join(repo, name)), { recursive: true });
  writeFileSync(join(repo, name), content);
  git('add', name);
}

function stageAllowlist(...paths) {
  const entries = paths.map((path) => ({ path, reason: 'large by design' }));
  stage(ALLOWLIST, JSON.stringify({ entries }));
}

function runGate(...args) {
  return spawnSync(process.execPath, [GATE, ...args], { cwd: repo, encoding: 'utf8' });
}

beforeEach(() => {
  repo = mkdtempSync(join(tmpdir(), 'futo-file-tokens-'));
  git('init', '-q');
});

afterEach(() => {
  rmSync(repo, { recursive: true, force: true });
});

describe('file token gate', () => {
  it('fails on a staged file over the limit and explains how to split it', () => {
    stage('big.ts', 'x'.repeat(MAX_BYTES + 1));

    const result = runGate();

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('big.ts  ~5,001 tokens');
    expect(result.stderr).toContain('How to split:');
  });

  it('passes a file exactly at the limit', () => {
    stage('ok.ts', 'x'.repeat(MAX_BYTES));

    expect(runGate().status).toBe(0);
  });

  it('measures the staged blob, not the working tree', () => {
    stage('small.ts', 'x');
    writeFileSync(join(repo, 'small.ts'), 'x'.repeat(MAX_BYTES + 1));

    expect(runGate().status).toBe(0);
  });

  it('with --files, measures the named files on disk, staged or not', () => {
    writeFileSync(join(repo, 'big.ts'), 'x'.repeat(MAX_BYTES + 1));
    writeFileSync(join(repo, 'small.ts'), 'x');

    const result = runGate('--files', 'big.ts', 'small.ts', 'gone.ts');

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('1 changed file(s) exceed');
    expect(result.stderr).toContain('big.ts  ~5,001 tokens');
    expect(runGate('--files', 'small.ts').status).toBe(0);
  });

  // A gate that cannot read a file has not measured it: only a path gone from the index is skipped.
  it('with --files, fails on a named file it cannot read, or one deleted only on disk', () => {
    writeFileSync(join(repo, 'locked.ts'), 'x');
    chmodSync(join(repo, 'locked.ts'), 0o000);
    stage('unstaged-delete.ts', 'x');
    rmSync(join(repo, 'unstaged-delete.ts'));

    // root reads a mode-000 file anyway (CI containers), and on Windows chmod only sets
    // read-only, so the file stays readable: only the deletion is checked there.
    const unreadable = process.platform !== 'win32' && process.getuid?.() !== 0;
    const files = unreadable ? ['locked.ts'] : [];
    for (const file of [...files, 'unstaged-delete.ts']) {
      const result = runGate('--files', file);
      expect(result.status, file).toBe(1);
      expect(result.stderr).toContain(`could not read 1 file(s)`);
      expect(result.stderr).toContain(`  ${file}`);
    }
  });

  it('fails on a staged file whose blob it cannot read', () => {
    stage('lost.ts', 'x');
    const blob = spawnSync('git', ['rev-parse', ':lost.ts'], {
      cwd: repo,
      encoding: 'utf8',
    }).stdout.trim();
    rmSync(join(repo, '.git/objects', blob.slice(0, 2), blob.slice(2)));

    const result = runGate();

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('could not read 1 file(s)');
    expect(result.stderr).toContain('  lost.ts');
  });

  it('with --all, says it is an audit and that only staged files block a commit', () => {
    stage('big.ts', 'x'.repeat(MAX_BYTES + 1));
    git(
      '-c',
      'user.name=t',
      '-c',
      'user.email=t@example.invalid',
      'commit',
      '-qm',
      'big',
      '--no-verify',
    );

    const result = runGate('--all');

    expect(result.status).toBe(1);
    expect(result.stderr).toMatch(/^Audit of every tracked file/);
    expect(result.stderr).toContain('1 tracked file(s) exceed');
    expect(runGate().status).toBe(0);
  });

  it('skips binary content without an allowlist entry', () => {
    stage('font.bin', Buffer.concat([Buffer.from([0]), Buffer.alloc(MAX_BYTES + 1, 1)]));
    stage('env.hdr', Buffer.alloc(MAX_BYTES + 1, 0xff));

    expect(runGate().status).toBe(0);
  });

  it('allows an oversized file only when the allowlist names its exact path', () => {
    stage('languages/en.json', 'x'.repeat(MAX_BYTES + 1));
    stage('languages/fr.json', 'x'.repeat(MAX_BYTES + 1));
    stageAllowlist('languages/en.json');

    const result = runGate();

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('languages/fr.json');
    expect(result.stderr).not.toContain('languages/en.json  ~');
  });

  it('does not exempt a file for carrying a generated-file header', () => {
    stage('Spec.kt', `// GENERATED FILE — DO NOT EDIT.\n${'x'.repeat(MAX_BYTES)}`);

    expect(runGate().status).toBe(1);
  });

  it('fails on an allowlist entry whose file is back under the limit or gone', () => {
    stage('small.json', 'x');
    stageAllowlist('small.json', 'deleted.json');

    const result = runGate();

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('no longer apply');
    expect(result.stderr).toContain('small.json');
    expect(result.stderr).toContain('deleted.json');
  });

  it('rejects an allowlist entry without a reason', () => {
    stage('big.json', 'x'.repeat(MAX_BYTES + 1));
    stage(ALLOWLIST, JSON.stringify({ entries: [{ path: 'big.json' }] }));

    const result = runGate();

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('needs a "path" and a "reason"');
  });
});
