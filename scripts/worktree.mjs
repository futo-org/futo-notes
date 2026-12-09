#!/usr/bin/env node
// `just wt` — the worktree lifecycle this repo never had.
//
// Worktrees had a birth (`git worktree add`, EnterWorktree, mr-qa's per-MR
// checkouts) but no death: on 2026-09-05 this machine held 123 of them, 86 with
// a cargo target/ (19 over 100 GB), 7 for branches already merged and 50
// untouched since July. `just qa-gc` reaps devices, nothing reaped checkouts.
//
//   just wt <name> [--branch <b>] [--base origin/main] [--no-install]
//       `just wt new <name>` is also accepted. A --branch that already exists locally
//       is checked out as it is (no --base); otherwise it is created from --base.
//       sibling checkout ../<repo>-<name>, deps installed, Rust cache starts cold.
//       Reflinks still walk every file and create metadata; automatic clones
//       stalled the workstation during MR reviews.
//       purpose recorded, ports printed. A name whose slot an existing checkout
//       holds is refused with a free variant suggested (slotClash). --share-slot
//       warns instead: only for a caller whose path is derived and cannot be
//       renamed (scripts/ios-remote keys the Mac checkout by the local worktree).
//       Remote branches are refreshed; fetched origin/mr-N snapshots are accepted
//       after checking the remote MR exists. Use a full refs/... base offline.
//   just wt list
//   just wt clone-target <dest>   (`just qa-clone-target`)
//       reflink-clone THIS checkout's target/ into an existing worktree, so run it from the
//       warm checkout (usually the primary), not from inside <dest>; fails
//       rather than fall back to a full copy.
//   just wt gc [--apply] [--idle-days 15] [--sizes] [--no-fetch]
//       report clean worktrees with all commits on a remote-tracking ref, plus
//       worktrees idle for at least --idle-days, including dirty worktrees.
//       Idle time uses file modification times, checkout creation, and the latest commit.
//       Ignored untracked files are skipped. --no-fetch uses cached remote refs.
//       --apply removes clean worktrees merged into origin/main, clean worktrees
//       whose HEAD has been on a remote-tracking ref for 24 hours (the local
//       branch stays), and any worktree idle for --idle-days — DISCARDING its
//       uncommitted edits. The primary checkout, current worktree, and locked worktrees stay.
//       Push time is when this clone's remote-tracking reflog first recorded the
//       commit (a push or a fetch), so it is never earlier than the real push; a
//       ref with no reflog entry gives no push time and keeps the worktree.
//       On macOS it also sweeps the ~/Library/{WebKit,Caches} folders of
//       `just tauri-dev` branches no worktree has checked out (lib/dev-app-storage.mjs).
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import process from 'node:process';

import { envLines, slotOf } from './lib/slot.mjs';
import { cmdGc } from './lib/worktree-gc.mjs';
import { collect, fmtDate, git, info, listWorktrees, primaryRoot } from './lib/worktree-git.mjs';

const die = (msg, code = 1) => {
  process.stderr.write(msg + '\n');
  process.exit(code);
};

/** ../<repo>-<name>, the naming convention every human-made worktree here uses. */
function siblingPath(primary, name) {
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(name)) {
    throw new Error(`worktree name '${name}' must be [A-Za-z0-9._-] and start alphanumeric`);
  }
  return path.join(path.dirname(primary), `${path.basename(primary)}-${name}`);
}

/**
 * Refuse a name whose slot an existing checkout already holds. Every port, the
 * QA sync server and device ownership are keyed by slot (lib/slot.mjs hashes the
 * path), so two checkouts on one slot read each other's apps: mr-470 and mr-477
 * once shared slot 7, one QA leg drove the other's app, and `qa-release` refused
 * to stop a server it could not prove was its own. The hash stays; this check
 * keeps a NEW worktree off an occupied slot and names a free variant.
 */
export function slotClash(primary, name, liveWorktrees) {
  const dest = siblingPath(primary, name);
  const holder = (p) => liveWorktrees.find((w) => w !== p && slotOf(w) === slotOf(p));
  const peer = holder(dest);
  if (!peer) return null;
  for (let i = 2; i < 100; i++) {
    const alt = `${name}-${i}`;
    const altPath = siblingPath(primary, alt);
    if (!liveWorktrees.includes(altPath) && !fs.existsSync(altPath) && !holder(altPath))
      return { slot: slotOf(dest), peer, alt };
  }
  return { slot: slotOf(dest), peer, alt: null };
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
  // An explicit --branch that already exists locally (an MR branch, say) is checked out as it is;
  // git refuses if another worktree has it. The default branch (the name) is always created fresh.
  const existing =
    typeof flags.branch === 'string' &&
    git(['show-ref', '--verify', '--quiet', `refs/heads/${branch}`], primary, { check: false }) !==
      null;
  if (existing && flags.base !== undefined)
    die(`branch '${branch}' already exists; omit --base to check it out as it is`);
  const base = existing ? null : typeof flags.base === 'string' ? flags.base : 'origin/main';
  if (fs.existsSync(dest)) die(`${dest} already exists`);
  const live = listWorktrees(primary)
    .map((w) => w.path)
    .filter((p) => fs.existsSync(p));
  const clash = slotClash(primary, name, live);
  if (clash && flags['share-slot'])
    info(`warning: '${name}' shares slot ${clash.slot} with ${clash.peer} (--share-slot)`);
  else if (clash)
    die(
      `worktree '${name}' would get slot ${clash.slot}, which ${clash.peer} already uses: the two ` +
        'would share ports, the QA sync server and device claims. ' +
        (clash.alt
          ? `Use another name, e.g. just wt new ${clash.alt} (keep your other flags).`
          : 'No nearby name has a free slot; remove finished worktrees first (just wt gc).'),
    );

  if (existing) {
    info(`git worktree add ${dest} ${branch}`);
    git(['worktree', 'add', dest, branch], primary);
  } else {
    const startPoint = prepareBase(base, primary);
    info(`git worktree add -b ${branch} ${dest} ${base}`);
    git(['worktree', 'add', '-b', branch, dest, startPoint], primary);
  }
  // Tauri's frontendDist: without it `cargo test -p futo-notes-tauri` fails to compile (M20).
  fs.mkdirSync(path.join(dest, 'dist'), { recursive: true });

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
  info(
    `worktree ready: ${dest} (branch ${branch}, ${existing ? 'existing branch' : `base ${base}`})`,
  );
  info('ports for this worktree:');
  info(envLines(dest));
  info(`next: cd ${dest} && just orient`);
}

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

function cmdCloneTarget(dest) {
  if (!dest) die('usage: just qa-clone-target <worktree dir>', 2);
  const src = path.resolve('target');
  const dst = path.join(path.resolve(dest), 'target');
  if (!fs.existsSync(src)) {
    // It copies FROM the checkout it runs in, so the usual mistake is running it inside the cold
    // worktree; name the warm side to run it from instead.
    let primary = null;
    try {
      primary = primaryRoot(process.cwd());
    } catch {
      /* not a git checkout: no primary to suggest */
    }
    const from =
      primary && fs.existsSync(path.join(primary, 'target'))
        ? `cd ${primary} && just qa-clone-target ${path.resolve(dest)}`
        : 'just qa-clone-target <dest> from a checkout that has a built target/';
    die(
      `no target/ in ${process.cwd()} to clone: qa-clone-target copies the target/ of the checkout it runs in. Run: ${from}`,
    );
  }
  if (!fs.existsSync(dest)) die(`worktree '${dest}' does not exist`);
  if (fs.existsSync(dst)) die(`'${dst}' already exists — remove it first`);
  const cmd = cloneTargetCommand(process.platform, src, dst);
  if (!cmd) die(`no copy-on-write clone on ${process.platform}`);
  cloneTarget(src, dst);
  info(`Cloned target/ → ${dst} (copy-on-write)`);
}

const USAGE =
  'usage: just wt [new] <name> [--branch b] [--base ref] [--no-install] [--share-slot] | just wt list | just wt clone-target <dest> | just wt gc [--apply] [--idle-days N] [--sizes] [--no-fetch]\n' +
  '  --branch naming an existing local branch checks it out as it is (omit --base)';

if (import.meta.main) {
  const [cmd, ...rest] = process.argv.slice(2);
  const flags = parseFlags(rest);
  try {
    // `help` is reserved: it once fell through to cmdNew and created a worktree named help.
    if (['help', '--help', '-h'].includes(cmd)) process.stdout.write(USAGE + '\n');
    else if (cmd === 'new') cmdNew(flags);
    else if (cmd === 'list') cmdList();
    else if (cmd === 'gc') cmdGc(flags);
    else if (cmd === 'clone-target') cmdCloneTarget(rest[0]);
    else if (cmd && !cmd.startsWith('-')) cmdNew(parseFlags([cmd, ...rest]));
    else die(USAGE, 2);
  } catch (error) {
    die(error.message);
  }
}
