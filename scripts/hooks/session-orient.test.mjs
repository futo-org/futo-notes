import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { expect, it } from 'vitest';

import { startTargetClone } from './session-orient.mjs';

it('clones the primary target/ only into a worktree that has none', () => {
  const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'session-orient-')));
  try {
    const primary = path.join(scratch, 'notes');
    const worktree = path.join(primary, '.claude/worktrees/lane');
    const git = (args) => {
      const result = spawnSync('git', args, { cwd: primary, encoding: 'utf8' });
      expect(result.status, result.stderr).toBe(0);
    };
    fs.mkdirSync(path.join(primary, 'apps'), { recursive: true });
    git(['init', '-b', 'main']);
    git([
      '-c',
      'user.name=Test',
      '-c',
      'user.email=t@example.com',
      'commit',
      '--allow-empty',
      '-m',
      'init',
    ]);
    git(['worktree', 'add', '-b', 'lane', worktree]);
    fs.mkdirSync(path.join(worktree, 'apps'));
    fs.mkdirSync(path.join(primary, 'target'));

    const calls = [];
    const spawn = (command, args, options) => {
      calls.push({ args: args.slice(1), cwd: options.cwd });
      return { unref() {} };
    };
    expect(startTargetClone(path.join(primary, 'apps'), { spawn })).toBeNull();
    expect(startTargetClone(path.join(worktree, 'apps'), { spawn })).toContain('target/');
    expect(calls).toEqual([{ args: ['clone-target', worktree], cwd: primary }]);
    fs.mkdirSync(path.join(worktree, 'target'));
    expect(startTargetClone(worktree, { spawn })).toBeNull();
    expect(calls).toHaveLength(1);
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
});
