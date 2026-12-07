// `just wt gc`: report and reap stale worktrees. Usage and rules are in the
// header of scripts/worktree.mjs.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';

import { sweepDevAppStorage } from './dev-app-storage.mjs';
import { collect, fmtDate, git, info, listWorktrees, primaryRoot } from './worktree-git.mjs';

const DAY_MS = 24 * 60 * 60 * 1000;
const PUSHED_GRACE_MS = DAY_MS;

function removalProtection(wt, primary, current, idle) {
  if (wt.bare) return 'bare';
  if (path.resolve(wt.path) === path.resolve(primary)) return 'primary';
  if (current && path.resolve(wt.path) === path.resolve(current)) return 'current';
  if (wt.locked) return 'locked';
  // Uncommitted edits protect a worktree only until it goes idle.
  if (wt.dirty > 0 && !idle) return 'dirty';
  return null;
}

function lstatIfPresent(file) {
  try {
    return fs.lstatSync(file, { throwIfNoEntry: false });
  } catch (error) {
    // A deleted directory may now be a file.
    if (error.code !== 'ENOTDIR') throw error;
  }
}

function lastEditTime(wt) {
  if (wt.bare || wt.missing) return null;
  const args = ['ls-files', '-t', '-z', '--cached', '--others', '--exclude-standard'];
  // Include HEAD paths to account for staged deletions as well as unstaged ones.
  if (wt.lastCommitMs !== null) args.push(`--with-tree=${wt.head}`);
  const files = git(args, wt.path, { check: false });
  if (files === null) return null;

  let latest = wt.lastCommitMs;
  const gitEntry = lstatIfPresent(path.join(wt.path, '.git'));
  if (gitEntry?.isFile()) latest = Math.max(latest ?? -Infinity, gitEntry.mtimeMs);
  for (const entry of files.split('\0')) {
    if (!entry) continue;
    let file = path.join(wt.path, entry.slice(2));
    let stat = lstatIfPresent(file);
    if (!stat && entry.startsWith('S ')) continue; // Sparse checkout.
    // A deletion updates the closest remaining parent directory.
    while (!stat && file !== wt.path) {
      file = path.dirname(file);
      stat = lstatIfPresent(file);
    }
    if (stat) latest = Math.max(latest ?? -Infinity, stat.mtimeMs);
  }
  return latest;
}

/**
 * Whether `head` is on any remote-tracking ref, and when this clone first saw it
 * there: per containing ref, the oldest reflog entry of the newest unbroken run that
 * contains it; the earliest across refs. `atMs` is null when no reflog entry says.
 */
function remotePush(head, primary) {
  const refs = git(
    ['for-each-ref', '--format=%(refname)', '--contains', head, 'refs/remotes'],
    primary,
    {
      check: false,
    },
  );
  const names = (refs ?? '').split('\n').filter(Boolean);
  let atMs = null;
  for (const ref of names) {
    const log = git(['log', '-g', '--date=unix', '--format=%H %gd', ref], primary, {
      check: false,
    });
    let arrived = null;
    for (const line of (log ?? '').split('\n').filter(Boolean)) {
      const [hash, selector] = line.split(' ');
      const seconds = Number(selector?.match(/@\{(\d+)\}$/)?.[1]);
      const contains =
        spawnSync('git', ['merge-base', '--is-ancestor', head, hash], { cwd: primary }).status ===
        0;
      if (!contains || !Number.isFinite(seconds)) break;
      arrived = seconds * 1000;
    }
    if (arrived !== null && (atMs === null || arrived < atMs)) atMs = arrived;
  }
  return { onRemote: names.length > 0, atMs };
}

function classifyWorktree(wt, { now, idleDays, primary, current }) {
  const lastEditMs = lastEditTime(wt);
  const ageDays = lastEditMs === null ? null : (now - lastEditMs) / DAY_MS;
  const idle = ageDays !== null && ageDays >= idleDays;
  const protectedBy = removalProtection(wt, primary, current, idle);
  const clean = !wt.bare && !wt.missing && wt.dirty === 0 && Boolean(wt.head);
  const remote =
    clean && !wt.merged ? remotePush(wt.head, primary) : { onRemote: false, atMs: null };
  const pushed = clean && (wt.merged || remote.onRemote);
  const pushedLongAgo = remote.atMs !== null && now - remote.atMs >= PUSHED_GRACE_MS;
  const candidate = protectedBy === null && (wt.missing || wt.merged || pushedLongAgo || idle);
  const reasons = [];
  if (wt.merged && clean) reasons.push('merged');
  else if (remote.atMs !== null) reasons.push(`pushed ${fmtAge(now - remote.atMs)}`);
  else if (pushed) reasons.push('pushed ?');
  if (idle) reasons.push(`idle ${Math.floor(ageDays)}d`);
  if (wt.missing) reasons.push('missing');
  return {
    ...wt,
    lastEditMs,
    pushed,
    pushedAtMs: remote.atMs,
    idle,
    candidate,
    reason: reasons.join(', '),
    protectedBy,
  };
}

function fmtAge(ms) {
  return ms < DAY_MS ? `${Math.floor(ms / (60 * 60 * 1000))}h` : `${Math.floor(ms / DAY_MS)}d`;
}

export function cmdGc(flags) {
  const primary = primaryRoot(process.cwd());
  const current = git(['rev-parse', '--show-toplevel'], process.cwd(), { check: false });
  const idleDays = Number(flags['idle-days'] ?? 15);
  const apply = flags.apply === true;

  if (apply) git(['worktree', 'prune'], primary);
  if (
    flags['no-fetch'] !== true &&
    git(['fetch', '--all', '--quiet', '--no-prune'], primary, { check: false }) === null
  ) {
    info('warning: could not refresh all remotes — using available remote-tracking refs');
  }
  const rows = collect(primary);
  const now = Date.now();
  const decided = rows.map((wt) => classifyWorktree(wt, { now, idleDays, primary, current }));
  const matches = decided.filter((d) => d.pushed || d.idle);
  const candidates = decided.filter((d) => d.candidate);
  const protectedCounts = {};
  for (const d of decided.filter((d) => d.protectedBy)) {
    protectedCounts[d.protectedBy] = (protectedCounts[d.protectedBy] ?? 0) + 1;
  }

  if (flags.json) {
    process.stdout.write(
      JSON.stringify({ apply, idleDays, matches, candidates, protectedCounts }, null, 2) + '\n',
    );
  } else {
    const shown = apply ? matches.concat(candidates.filter((d) => d.missing)) : matches;
    process.stdout.write(
      `worktree gc (${apply ? 'APPLY' : 'dry run'}) — ${shown.length} shown of ${decided.length} worktrees; idle threshold ${idleDays}d\n`,
    );
    process.stdout.write(
      `  REASON               LAST EDIT   ACTION          SIZE    BRANCH                            PATH\n`,
    );
    for (const d of shown) {
      const size = flags.sizes && !d.missing ? duHuman(d.path) : '';
      const action = d.candidate ? 'remove' : d.protectedBy ? `keep (${d.protectedBy})` : 'keep';
      process.stdout.write(
        `  ${d.reason.padEnd(20)} ${fmtDate(d.lastEditMs).padEnd(11)} ${action.padEnd(15)} ${size.padEnd(7)} ${(d.branch ?? '(detached)').slice(0, 33).padEnd(33)} ${d.path}\n`,
      );
    }
    const prot = Object.entries(protectedCounts)
      .map(([k, v]) => `${v} ${k}`)
      .join(', ');
    process.stdout.write(`  Currently protected across all worktrees — ${prot || 'none'}\n`);
    if (!apply && matches.some((d) => d.candidate)) {
      process.stdout.write(
        `  re-run with --apply to remove worktrees marked remove (add --sizes to see disk first)\n`,
      );
    }
  }

  if (!apply) {
    sweepDevAppStorage(
      decided.filter((d) => !d.candidate && d.branch).map((d) => d.branch),
      { apply: false },
    );
    return;
  }
  let removed = 0;
  for (const d of candidates) {
    try {
      // An idle dirty tree is discarded on purpose. Re-check its age right before
      // forcing, so an edit made after inspection keeps the tree.
      const force = d.dirty > 0 && !d.missing;
      if (force) {
        const lastEditMs = lastEditTime(d);
        if (lastEditMs === null || (Date.now() - lastEditMs) / DAY_MS < idleDays) {
          throw new Error('edited since inspection');
        }
      }
      // A commit made since inspection may be reachable only from this tree's HEAD.
      if (!d.missing && d.head && git(['rev-parse', 'HEAD'], d.path, { check: false }) !== d.head) {
        throw new Error('HEAD moved since inspection');
      }
      git(['worktree', 'remove', ...(force ? ['--force'] : []), d.path], primary);
      if (d.branch && d.merged) git(['branch', '-d', d.branch], primary, { check: false });
      removed++;
      info(`removed ${d.path}`);
    } catch (error) {
      info(`kept ${d.path}: ${error.message.split('\n')[0]}`);
    }
  }
  info(`removed ${removed} of ${candidates.length}; devices they owned: just qa-gc`);
  const remaining = listWorktrees(primary);
  sweepDevAppStorage(remaining.map((wt) => wt.branch).filter(Boolean), { apply: true });
}

function duHuman(p) {
  const r = spawnSync('du', ['-sh', p], { encoding: 'utf8' });
  return r.status === 0 ? r.stdout.split('\t')[0].trim() : '?';
}
