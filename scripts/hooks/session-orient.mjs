#!/usr/bin/env node
// Claude Code SessionStart hook: inject `just orient` so every session opens
// knowing which worktree and slot it is in, what it owns, and what is dirty —
// instead of rediscovering the slot model from the verify skill each time.
// The hook input's `cwd` is the worktree even when CLAUDE_PROJECT_DIR is the
// primary checkout (EnterWorktree sessions), so orientation is computed there.
// It also starts warming a worktree's cargo target/ (startTargetClone).
import { spawn as spawnChild, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { cloneTargetCommand } from '../worktree.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ORIENT = path.join(HERE, '..', 'agent-orient.mjs');
const WORKTREE = path.join(HERE, '..', 'worktree.mjs');

export function orientationFor(cwd, { spawn = spawnSync } = {}) {
  const result = spawn(process.execPath, [ORIENT], {
    cwd,
    encoding: 'utf8',
    timeout: 20_000,
  });
  if (result.status !== 0) {
    return `just orient failed (exit ${result.status}): ${(result.stderr || '').trim().slice(0, 400)}`;
  }
  return result.stdout.trim();
}

// A worktree made without `just wt` (the Claude app's, EnterWorktree's) has no
// target/, so its first cargo build is cold. Clone the primary checkout's in
// the background (`just qa-clone-target`): ~30 s, longer than this hook may
// block. Best effort: a failed clone is silent and the first build runs cold.
export function startTargetClone(cwd, { spawn = spawnChild } = {}) {
  const git = spawnSync(
    'git',
    ['rev-parse', '--path-format=absolute', '--show-toplevel', '--git-common-dir'],
    { cwd, encoding: 'utf8' },
  );
  if (git.status !== 0 || !cloneTargetCommand(process.platform, '', '')) return null;
  const [checkout, commonDir] = git.stdout.trim().split('\n');
  const primary = path.dirname(commonDir);
  if (
    checkout === primary ||
    fs.existsSync(path.join(checkout, 'target')) ||
    !fs.existsSync(path.join(primary, 'target'))
  ) {
    return null;
  }
  spawn(process.execPath, [WORKTREE, 'clone-target', checkout], {
    cwd: primary,
    detached: true,
    stdio: 'ignore',
  }).unref();
  return "Cloning the primary checkout's target/ into this worktree in the background (~30 s; skipped if the filesystem cannot clone). A cargo command started before target/ appears builds cold.";
}

async function main() {
  let raw = '';
  for await (const chunk of process.stdin) raw += chunk;
  let cwd = process.cwd();
  try {
    cwd = JSON.parse(raw).cwd || cwd;
  } catch {
    // no JSON: run against the current directory
  }
  const cloning = startTargetClone(cwd);
  const text = orientationFor(cwd);
  process.stdout.write(
    JSON.stringify({
      hookSpecificOutput: {
        hookEventName: 'SessionStart',
        additionalContext: cloning ? `${text}\n${cloning}` : text,
      },
    }) + '\n',
  );
}

if (import.meta.main) {
  main().catch((error) => {
    process.stderr.write(`session-orient hook error (ignored): ${error.message}\n`);
  });
}
