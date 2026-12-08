// Git helpers and worktree inspection shared by `just wt` (scripts/worktree.mjs)
// and its gc command (worktree-gc.mjs).
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';

export const info = (msg) => process.stderr.write(msg + '\n');
export function git(args, cwd, { check = true } = {}) {
  const result = spawnSync('git', args, { cwd, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (check && result.status !== 0) {
    throw new Error(`git ${args.join(' ')} failed: ${(result.stderr || '').trim()}`);
  }
  return result.status === 0 ? result.stdout.trim() : null;
}

export function listWorktrees(primary) {
  const out = [];
  let cur = null;
  for (const line of git(['worktree', 'list', '--porcelain', '-z'], primary).split('\0')) {
    if (line.startsWith('worktree ')) {
      cur = { path: line.slice(9), head: null, branch: null, detached: false, bare: false };
      out.push(cur);
    } else if (!cur) {
      continue;
    } else if (line.startsWith('HEAD ')) cur.head = line.slice(5);
    else if (line.startsWith('branch ')) cur.branch = line.slice(7).replace(/^refs\/heads\//, '');
    else if (line === 'detached') cur.detached = true;
    else if (line === 'bare') cur.bare = true;
    else if (line === 'locked' || line.startsWith('locked ')) cur.locked = true;
  }
  return out;
}

/** The checkout that owns .git — worktrees hang off it. */
export function primaryRoot(cwd) {
  const common = git(['rev-parse', '--git-common-dir'], cwd);
  return path.dirname(path.resolve(cwd, common));
}

export function collect(primary) {
  const hasOriginMain =
    git(['rev-parse', '--verify', '--quiet', 'refs/remotes/origin/main'], primary, {
      check: false,
    }) !== null;
  return listWorktrees(primary).map((wt) => inspect(wt, primary, { hasOriginMain }));
}

export const fmtDate = (ms) => (ms == null ? '-' : new Date(ms).toISOString().slice(0, 10));

function inspect(wt, primary, { hasOriginMain }) {
  if (wt.bare) return { ...wt, dirty: 0 };
  if (!fs.existsSync(wt.path)) return { ...wt, missing: true, dirty: 0 };
  const status = git(
    [
      '--no-optional-locks',
      'status',
      '--porcelain',
      '--untracked-files=normal',
      '--ignore-submodules=none',
    ],
    wt.path,
    {
      check: false,
    },
  );
  const dirty = status === null ? 1 : status.split('\n').filter(Boolean).length;
  const lastCommit = git(['log', '-1', '--format=%ct', wt.head ?? 'HEAD'], primary, {
    check: false,
  });
  const merged =
    hasOriginMain && wt.head
      ? spawnSync('git', ['merge-base', '--is-ancestor', wt.head, 'refs/remotes/origin/main'], {
          cwd: primary,
        }).status === 0
      : false;
  return {
    ...wt,
    missing: false,
    dirty,
    merged,
    lastCommitMs: lastCommit ? Number(lastCommit) * 1000 : null,
  };
}
