import { describe, expect, it } from 'vitest';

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
});
