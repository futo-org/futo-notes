#!/usr/bin/env node
// `just wt` — the worktree lifecycle this repo never had.
//
// Worktrees had a birth (`git worktree add`, EnterWorktree, mr-qa's per-MR
// checkouts) but no death: on 2026-09-05 this machine held 123 of them, 86 with
// a cargo target/ (19 over 100 GB), 7 for branches already merged and 50
// untouched since July. `just qa-gc` reaps devices, nothing reaped checkouts.
//
//   just wt <name> [--branch <b>] [--base origin/main] [--no-install]
//       `just wt new <name>` is also accepted.
//       sibling checkout ../<repo>-<name>, deps installed, Rust cache starts cold.
//       Reflinks still walk every file and create metadata; automatic clones
//       stalled the workstation during MR reviews.
//       purpose recorded, ports printed.
//       Remote branches are refreshed; fetched origin/mr-N snapshots are accepted
//       after checking the remote MR exists. Use a full refs/... base offline.
//   just wt list
//   just wt clone-target <dest>   (`just qa-clone-target`)
//       reflink-clone THIS checkout's target/ into an existing worktree; fails
//       rather than fall back to a full copy.
//   just wt gc [--apply] [--idle-days 15] [--sizes] [--no-fetch]
//       report clean worktrees with all commits on a remote-tracking ref, plus
//       worktrees idle for at least --idle-days, including dirty worktrees.
//       Idle time uses file modification times, checkout creation, and the latest commit.
//       Ignored untracked files are skipped. --no-fetch uses cached remote refs.
//       --apply removes clean worktrees merged into origin/main, and any worktree
//       idle for --idle-days — DISCARDING its uncommitted edits. The primary checkout, current worktree, and locked worktrees stay.
//       On macOS it also sweeps the ~/Library/{WebKit,Caches} folders of
//       `just tauri-dev` branches no worktree has checked out (lib/dev-app-storage.mjs).
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import process from 'node:process';

import { sweepDevAppStorage } from './lib/dev-app-storage.mjs';
import { envLines } from './lib/slot.mjs';

const DAY_MS = 24 * 60 * 60 * 1000;

const info = (msg) => process.stderr.write(msg + '\n');
const die = (msg, code = 1) => {
  process.stderr.write(msg + '\n');
  process.exit(code);
};

function git(args, cwd, { check = true } = {}) {
  const result = spawnSync('git', args, { cwd, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (check && result.status !== 0) {
    throw new Error(`git ${args.join(' ')} failed: ${(result.stderr || '').trim()}`);
  }
  return result.status === 0 ? result.stdout.trim() : null;
}

function listWorktrees(primary) {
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
function primaryRoot(cwd) {
  const common = git(['rev-parse', '--git-common-dir'], cwd);
  return path.dirname(path.resolve(cwd, common));
}

/** ../<repo>-<name>, the naming convention every human-made worktree here uses. */
function siblingPath(primary, name) {
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(name)) {
    throw new Error(`worktree name '${name}' must be [A-Za-z0-9._-] and start alphanumeric`);
  }
  return path.join(path.dirname(primary), `${path.basename(primary)}-${name}`);
}

/** Copy-on-write clone command, or null on unsupported platforms. `-p` keeps
 *  artifact mtimes: copy-time mtimes would look newer than the worktree's
 *  checked-out sources and cargo would reuse the primary checkout's stale crates. */
export function cloneTargetCommand(platform, src, dst) {
  if (platform === 'darwin') return ['cp', ['-Rpc', src, dst]];
  if (platform === 'linux') return ['cp', ['-Rp', '--reflink=always', src, dst]];
  return null;
}

/** Publish only a complete clone; cleanup never owns a concurrent builder's target/. */
function cloneTarget(src, dst) {
  const staging = fs.mkdtempSync(path.join(path.dirname(dst), '.target-clone-'));
  try {
    // macOS `cp -c` silently falls back to a full copy across volumes.
    if (fs.statSync(src).dev !== fs.statSync(staging).dev)
      throw new Error(`${src} is on another volume, so the copy would not be copy-on-write`);
    const partial = path.join(staging, 'target');
    const cmd = cloneTargetCommand(process.platform, src, partial);
    if (!cmd) throw new Error(`no copy-on-write clone on ${process.platform}`);
    const result = spawnSync(cmd[0], cmd[1], {
      stdio: ['ignore', 'ignore', 'pipe'],
      encoding: 'utf8',
    });
    if (result.status !== 0)
      throw new Error((result.stderr || '').trim().split('\n')[0] || 'copy failed');
    if (fs.existsSync(dst)) throw new Error(`target/ appeared during clone; preserving ${dst}`);
    fs.renameSync(partial, dst);
  } finally {
    fs.rmSync(staging, { recursive: true, force: true });
  }
}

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

function classifyWorktree(wt, { now, idleDays, primary, current }) {
  const lastEditMs = lastEditTime(wt);
  const ageDays = lastEditMs === null ? null : (now - lastEditMs) / DAY_MS;
  const idle = ageDays !== null && ageDays >= idleDays;
  const protectedBy = removalProtection(wt, primary, current, idle);
  const pushed = Boolean(
    !wt.bare &&
    !wt.missing &&
    wt.dirty === 0 &&
    wt.head &&
    (wt.merged ||
      git(
        ['for-each-ref', '--count=1', '--format=%(refname)', '--contains', wt.head, 'refs/remotes'],
        primary,
        { check: false },
      )),
  );
  const candidate = protectedBy === null && (wt.missing || wt.merged || idle);
  const reasons = [];
  if (pushed) reasons.push('pushed');
  if (idle) reasons.push(`idle ${Math.floor(ageDays)}d`);
  if (wt.missing) reasons.push('missing');
  return { ...wt, lastEditMs, pushed, idle, candidate, reason: reasons.join(', '), protectedBy };
}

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

function parseFlags(args) {
  const flags = { _: [] };
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (a.startsWith('--')) {
      const key = a.slice(2);
      const next = args[i + 1];
      if (next !== undefined && !next.startsWith('--')) {
        flags[key] = next;
        i++;
      } else flags[key] = true;
    } else flags._.push(a);
  }
  return flags;
}

function prepareBase(base, primary) {
  // Explicit refs and local branches/tags are snapshots, even with a slash in
  // their names. Let Git's namespace resolution distinguish them from remotes.
  if (base.startsWith('refs/')) return base;
  // Symbolic rev-parse can succeed with empty output for ambiguous short names.
  // Check exact local namespaces before considering a remote-tracking ref.
  const localRefs = [`refs/heads/${base}`, `refs/tags/${base}`].filter(
    (ref) => git(['show-ref', '--verify', '--quiet', ref], primary, { check: false }) !== null,
  );
  if (localRefs.length > 1)
    throw new Error(`base '${base}' is ambiguous; use a full refs/... name`);
  if (localRefs.length === 1) return localRefs[0];
  const resolved = git(
    ['rev-parse', '--symbolic-full-name', '--verify', '--quiet', base],
    primary,
    {
      check: false,
    },
  );
  if (resolved && !resolved.startsWith('refs/remotes/')) return resolved;
  // Remote HEAD aliases refresh their canonical target. Match configured
  // remote names rather than splitting at a slash: remote names may contain one.
  const remoteBase = resolved?.startsWith('refs/remotes/')
    ? resolved.slice('refs/remotes/'.length)
    : base;
  const remote = git(['remote'], primary)
    .split('\n')
    .filter(Boolean)
    .sort((a, b) => b.length - a.length)
    .find((name) => remoteBase.startsWith(`${name}/`));
  if (!remote) return base;

  const branch = remoteBase.slice(remote.length + 1);
  const branchRef = `refs/heads/${branch}`;
  const trackingRef = `refs/remotes/${remote}/${branch}`;
  const mr = branch.match(/^mr-(\d+)$/);
  const mrRef = mr ? `refs/merge-requests/${mr[1]}/head` : null;
  // A failed probe is fatal. In particular, never turn a fetch failure or a
  // deleted remote branch into success using a stale remote-tracking ref.
  const advertised = git(
    ['ls-remote', '--refs', remote, branchRef, ...(mrRef ? [mrRef] : [])],
    primary,
  )
    .split('\n')
    .map((line) => line.split('\t')[1]);
  if (advertised.includes(branchRef)) {
    info(`fetching ${base}…`);
    git(['fetch', '--quiet', remote, `+${branchRef}:${trackingRef}`], primary);
    return trackingRef;
  }
  if (mrRef && advertised.includes(mrRef) && resolved === trackingRef) return trackingRef;
  throw new Error(`remote branch ${remote} ${branchRef} does not exist`);
}

function cmdNew(flags) {
  const name = flags._[0];
  if (!name) die('usage: just wt new <name> [--branch <b>] [--base origin/main] [--no-install]');
  const primary = primaryRoot(process.cwd());
  const dest = siblingPath(primary, name);
  const branch = typeof flags.branch === 'string' ? flags.branch : name;
  const base = typeof flags.base === 'string' ? flags.base : 'origin/main';
  if (fs.existsSync(dest)) die(`${dest} already exists`);

  const startPoint = prepareBase(base, primary);
  info(`git worktree add -b ${branch} ${dest} ${base}`);
  git(['worktree', 'add', '-b', branch, dest, startPoint], primary);

  const gitDir = path.resolve(dest, git(['rev-parse', '--git-dir'], dest));
  fs.writeFileSync(
    path.join(gitDir, 'futo-purpose.json'),
    JSON.stringify(
      {
        name,
        branch,
        base,
        created: new Date().toISOString(),
        session: process.env.CLAUDE_CODE_SESSION_ID ?? null,
        by: os.userInfo().username,
      },
      null,
      2,
    ) + '\n',
  );

  if (!flags['no-install']) {
    info('pnpm install…');
    const r = spawnSync('pnpm', ['install'], { cwd: dest, stdio: 'inherit' });
    if (r.status !== 0) info('pnpm install failed — run `just install` in the worktree');
  }

  process.stdout.write(`${dest}\n`);
  info('');
  info(`worktree ready: ${dest} (branch ${branch}, base ${base})`);
  info('ports for this worktree:');
  info(envLines(dest));
  info(`next: cd ${dest} && just orient`);
}

function collect(primary) {
  const hasOriginMain =
    git(['rev-parse', '--verify', '--quiet', 'refs/remotes/origin/main'], primary, {
      check: false,
    }) !== null;
  return listWorktrees(primary).map((wt) => inspect(wt, primary, { hasOriginMain }));
}

const fmtDate = (ms) => (ms == null ? '-' : new Date(ms).toISOString().slice(0, 10));

function cmdList() {
  const primary = primaryRoot(process.cwd());
  const rows = collect(primary);
  process.stdout.write(`LAST        DIRTY MERGED  BRANCH                                PATH\n`);
  for (const wt of rows) {
    process.stdout.write(
      `${fmtDate(wt.lastCommitMs).padEnd(11)} ${String(wt.missing ? '?' : wt.dirty).padStart(5)} ${(wt.merged ? 'yes' : 'no').padEnd(7)} ${(wt.branch ?? (wt.detached ? '(detached)' : '?')).slice(0, 37).padEnd(37)} ${wt.path}\n`,
    );
  }
}

function cmdGc(flags) {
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
      `  REASON             LAST EDIT   ACTION          SIZE    BRANCH                            PATH\n`,
    );
    for (const d of shown) {
      const size = flags.sizes && !d.missing ? duHuman(d.path) : '';
      const action = d.candidate ? 'remove' : d.protectedBy ? `keep (${d.protectedBy})` : 'keep';
      process.stdout.write(
        `  ${d.reason.padEnd(18)} ${fmtDate(d.lastEditMs).padEnd(11)} ${action.padEnd(15)} ${size.padEnd(7)} ${(d.branch ?? '(detached)').slice(0, 33).padEnd(33)} ${d.path}\n`,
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

function cmdCloneTarget(dest) {
  if (!dest) die('usage: just qa-clone-target <worktree dir>', 2);
  const src = path.resolve('target');
  const dst = path.join(path.resolve(dest), 'target');
  if (!fs.existsSync(src)) die(`no target/ in ${process.cwd()} — build here once first`);
  if (!fs.existsSync(dest)) die(`worktree '${dest}' does not exist`);
  if (fs.existsSync(dst)) die(`'${dst}' already exists — remove it first`);
  const cmd = cloneTargetCommand(process.platform, src, dst);
  if (!cmd) die(`no copy-on-write clone on ${process.platform}`);
  cloneTarget(src, dst);
  info(`Cloned target/ → ${dst} (copy-on-write)`);
}

if (import.meta.main) {
  const [cmd, ...rest] = process.argv.slice(2);
  const flags = parseFlags(rest);
  try {
    if (cmd === 'new') cmdNew(flags);
    else if (cmd === 'list') cmdList();
    else if (cmd === 'gc') cmdGc(flags);
    else if (cmd === 'clone-target') cmdCloneTarget(rest[0]);
    else if (cmd && !cmd.startsWith('-')) cmdNew(parseFlags([cmd, ...rest]));
    else
      die(
        'usage: just wt [new] <name> [--branch b] [--base ref] | just wt list | just wt gc [--apply] [--idle-days N] [--sizes] [--no-fetch]',
        2,
      );
  } catch (error) {
    die(error.message);
  }
}
