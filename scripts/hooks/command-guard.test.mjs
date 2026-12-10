import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { afterAll, beforeAll, describe, expect, it } from 'vitest';

import { verdict } from './command-guard.mjs';

const id = (cmd) => verdict(cmd, '/nonexistent')?.id ?? null;

describe('command-guard', () => {
  it('refuses cargo tauri except the sanctioned prod-config dev run', () => {
    expect(id('cd apps/tauri && cargo tauri build')).toBe('cargo-tauri');
    expect(id('cargo tauri ios dev')).toBe('cargo-tauri');
    expect(
      id('cd apps/tauri && cargo tauri dev --config src-tauri/tauri.prod.conf.json'),
    ).toBeNull();
    expect(id('just tauri-dev')).toBeNull();
  });

  it('refuses killing by process name', () => {
    expect(id('pkill -f vite')).toBe('kill-by-name');
    expect(id('sleep 1; killall node')).toBe('kill-by-name');
    expect(id('kill 1234')).toBeNull();
    expect(id('just qa-target kill')).toBeNull();
    expect(id('pgrep -fl vite')).toBeNull();
  });

  it('refuses a kill fed by a name lookup', () => {
    expect(id('kill $(pgrep -f vite)')).toBe('kill-by-name');
    expect(id('pgrep -f vite | xargs kill')).toBe('kill-by-name');
    expect(id('kill -9 `pidof node`')).toBe('kill-by-name');
    expect(id('kill "$(pgrep -n -f vite)"')).toBe('kill-by-name');
    expect(id('kill "`pidof -s node`"')).toBe('kill-by-name');
    expect(id('pgrep -f vite | xargs /bin/kill')).toBe('kill-by-name');
    expect(id('kill $(lsof -ti tcp:5218)')).toBeNull();
    expect(id('pgrep -af vite; kill -0 "$server_pid"')).toBeNull();
  });

  it('sees through shell keywords and bash -c', () => {
    expect(id('if true; then pkill -f vite; fi')).toBe('kill-by-name');
    expect(id('for i in 1 2; do cargo tauri build; done')).toBe('cargo-tauri');
    expect(id('while true; do git push --force origin x; done')).toBe('force-push');
    expect(id("bash -c 'pkill -f vite'")).toBe('kill-by-name');
    expect(id("sh -lc 'cd apps/tauri && cargo tauri build'")).toBe('cargo-tauri');
    expect(id("bash -e -c 'cargo tauri build'")).toBe('cargo-tauri');
    expect(id("bash -c 'set -e\ncargo tauri build'")).toBe('cargo-tauri');
    expect(id("bash -c 'echo ok'")).toBeNull();
  });

  it('refuses a bare force push but allows --force-with-lease', () => {
    expect(id('git push --force origin feat')).toBe('force-push');
    expect(id('git push -f origin feat')).toBe('force-push');
    expect(id('git push --force-with-lease origin feat')).toBeNull();
    expect(id('git push -u origin feat')).toBeNull();
  });

  it('only fires on commands that run, not on text that mentions them', () => {
    expect(id("rg -n 'cargo tauri' .claude")).toBeNull();
    expect(id("cat <<'EOF'\nDo not use git push --force.\nEOF")).toBeNull();
    expect(id('git push origin topic && rg -f patterns.txt src')).toBeNull();
    expect(id('echo done # pkill -f vite')).toBeNull();
    expect(id('cargo tauri build # cargo tauri dev --config src-tauri/tauri.prod.conf.json')).toBe(
      'cargo-tauri',
    );
    expect(id('cargo tauri dev --config src-tauri/tauri.prod.conf.json.bak')).toBe('cargo-tauri');
  });

  it('catches force pushes to main and +refspecs', () => {
    expect(id('git push --force-with-lease origin main')).toBe('force-push');
    expect(id('git push origin +HEAD:refs/heads/topic')).toBe('force-push');
    expect(id('git push -uf origin topic')).toBe('force-push');
    expect(id('git push --force-with-lease origin topic')).toBeNull();
  });

  it('allows git stash outside a linked worktree', () => {
    expect(id('git stash')).toBeNull();
  });

  describe('in a linked worktree', () => {
    let root;
    let wt;
    beforeAll(() => {
      root = fs.mkdtempSync(path.join(os.tmpdir(), 'command-guard-'));
      const git = (...args) => execFileSync('git', args, { cwd: root, stdio: 'ignore' });
      git('init', '-q', 'main');
      execFileSync(
        'git',
        ['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '--allow-empty', '-m', 'x'],
        {
          cwd: path.join(root, 'main'),
          stdio: 'ignore',
        },
      );
      execFileSync('git', ['worktree', 'add', '-q', '--detach', path.join(root, 'lane')], {
        cwd: path.join(root, 'main'),
        stdio: 'ignore',
      });
      wt = path.join(root, 'lane');
    });
    afterAll(() => fs.rmSync(root, { recursive: true, force: true }));
    const at = (cmd) => verdict(cmd, wt)?.id ?? null;

    it('refuses stash, including inside a shell keyword, but allows reading it', () => {
      expect(at('git stash')).toBe('stash-in-worktree');
      expect(at('git stash pop')).toBe('stash-in-worktree');
      expect(at('if git stash; then echo saved; fi')).toBe('stash-in-worktree');
      expect(at('if false; then cd /tmp; fi; git stash pop')).toBe('stash-in-worktree');
      expect(at('git stash list')).toBeNull();
      expect(at('git stash -h')).toBeNull();
      expect(at('git stash show -p stash@{0}')).toBeNull();
      expect(at(`git -C ${path.join(root, 'main')} stash`)).toBeNull();
    });
  });
});
