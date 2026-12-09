import { expect, it } from 'vitest';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

it('counts each papercut ID once after union merges and keeps resolves idempotent', () => {
  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'futo-orient-log-'));
  const git = (...args) => {
    const result = spawnSync('git', args, { cwd: scratch, encoding: 'utf8' });
    expect(result.status, result.stderr).toBe(0);
  };
  try {
    git('init', '-q');
    git(
      '-c',
      'user.name=Test',
      '-c',
      'user.email=test@example.com',
      'commit',
      '--allow-empty',
      '-qm',
      'initial',
    );
    const cut = {
      kind: 'cut',
      id: 'pc_000000000001',
      ts: '2026-01-01T00:00:00Z',
      text: 'open',
      severity: 'minor',
      tags: [],
    };
    const closed = { ...cut, id: 'pc_000000000002', text: 'closed' };
    const resolve = { kind: 'resolve', id: closed.id };
    fs.writeFileSync(
      path.join(scratch, '.papercuts.jsonl'),
      [cut, cut, closed, resolve, resolve].map(JSON.stringify).join('\n') + '\n',
    );
    const result = spawnSync(
      process.execPath,
      [fileURLToPath(new URL('./agent-orient.mjs', import.meta.url)), '--json', '--base', 'HEAD'],
      { cwd: scratch, encoding: 'utf8' },
    );
    expect(result.status, result.stderr).toBe(0);
    expect(JSON.parse(result.stdout).papercuts).toMatchObject({ open: 1, total: 2 });
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
});

it('names a tool installed in ~/.cargo/bin that the shell PATH omits', () => {
  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'futo-orient-path-'));
  try {
    const home = path.join(scratch, 'home');
    const bin = path.join(scratch, 'bin');
    const cargoBin = path.join(home, '.cargo', 'bin');
    fs.mkdirSync(bin);
    fs.mkdirSync(cargoBin, { recursive: true });
    // A PATH holding only node and git, so every probed tool is missing from it.
    const gitPath = spawnSync('sh', ['-c', 'command -v git'], { encoding: 'utf8' }).stdout.trim();
    fs.symlinkSync(process.execPath, path.join(bin, 'node'));
    fs.symlinkSync(gitPath, path.join(bin, 'git'));
    fs.writeFileSync(path.join(cargoBin, 'just'), '#!/bin/sh\n', { mode: 0o755 });
    const repo = path.join(scratch, 'repo');
    fs.mkdirSync(repo);
    const git = (...args) => spawnSync('git', args, { cwd: repo, encoding: 'utf8' });
    git('init', '-q');
    git(
      '-c',
      'user.name=T',
      '-c',
      'user.email=t@example.com',
      'commit',
      '--allow-empty',
      '-qm',
      'i',
    );
    const orient = (...args) =>
      spawnSync(
        process.execPath,
        [fileURLToPath(new URL('./agent-orient.mjs', import.meta.url)), '--base', 'HEAD', ...args],
        { cwd: repo, encoding: 'utf8', env: { ...process.env, HOME: home, PATH: bin } },
      );

    const json = orient('--json');
    expect(json.status, json.stderr).toBe(0);
    const data = JSON.parse(json.stdout);
    expect(data.tools.just).toBeNull();
    expect(data.toolsOffPath).toEqual({ just: path.join(cargoBin, 'just') });
    const text = orient().stdout;
    expect(text).toContain(`NOT ON PATH but installed: just=${path.join(cargoBin, 'just')}`);
    expect(text).toContain(`export PATH="${cargoBin}:$PATH"`);
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
});
