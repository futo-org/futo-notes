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
    expect(id('git push --force origin feat')).toBe('bare-force-push');
    expect(id('git push -f origin feat')).toBe('bare-force-push');
    expect(id('git push --force-with-lease origin feat')).toBeNull();
    expect(id('git push -u origin feat')).toBeNull();
  });

  it('allows git stash outside a linked worktree', () => {
    expect(id('git stash')).toBeNull();
  });
});
