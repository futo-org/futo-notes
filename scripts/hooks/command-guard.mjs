#!/usr/bin/env node
// Claude Code PreToolUse hook for Bash: refuses commands this repo has learned
// are always wrong for an agent, and says what to run instead. The reasons are
// the documentation; AGENTS.md no longer restates them.
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

function isLinkedWorktree(cwd) {
  const git = (arg) =>
    spawnSync('git', ['rev-parse', '--path-format=absolute', arg], {
      cwd,
      encoding: 'utf8',
    }).stdout?.trim();
  const gitDir = git('--git-dir');
  const common = git('--git-common-dir');
  return Boolean(gitDir && common && gitDir !== common);
}

export const GUARDS = [
  {
    id: 'cargo-tauri',
    test: (cmd) =>
      /\bcargo\s+tauri\b/.test(cmd) &&
      !/cargo tauri dev --config src-tauri\/tauri\.prod\.conf\.json/.test(cmd),
    reason:
      'Do not call `cargo tauri` directly: `just tauri-dev` / `just build` own the overlays, dev ids and worktree isolation. Mobile is native (`just ios-native`, `just android-native`); there is no Tauri mobile shell.',
  },
  {
    id: 'stash-in-worktree',
    test: (cmd, cwd) => /\bgit\s+stash\b/.test(cmd) && isLinkedWorktree(cwd),
    reason:
      "Do not `git stash` in a linked worktree: refs/stash is shared by every worktree of this repo, so a pop can restore a parallel lane's work over yours. Commit to your branch (a WIP commit is fine) instead.",
  },
  {
    id: 'kill-by-name',
    test: (cmd) => /(^|[;&|]\s*|\s)(pkill|killall)\s/.test(cmd),
    reason:
      'Do not kill processes by name: `pkill -f vite` / `killall` reach every checkout on this machine. Terminate by identity: `just qa-target kill`, the PID or process group you started, or a port from `just ports`.',
  },
  {
    id: 'bare-force-push',
    test: (cmd) => /\bgit\s+push\b/.test(cmd) && /(\s--force(?![-\w])|\s-f\b)/.test(cmd),
    reason:
      'Use `git push --force-with-lease`, never a bare `--force`/`-f`, and never force-push main.',
  },
];

export function verdict(command, cwd) {
  const hit = GUARDS.find((g) => g.test(command, cwd));
  return hit ? { id: hit.id, reason: hit.reason } : null;
}

async function main() {
  let raw = '';
  for await (const chunk of process.stdin) raw += chunk;
  let input;
  try {
    input = JSON.parse(raw);
  } catch {
    return;
  }
  const command = input?.tool_input?.command;
  if (typeof command !== 'string') return;
  const hit = verdict(command, input.cwd || process.cwd());
  if (!hit) return;
  process.stdout.write(
    JSON.stringify({
      hookSpecificOutput: {
        hookEventName: 'PreToolUse',
        permissionDecision: 'deny',
        permissionDecisionReason: `[command-guard:${hit.id}] ${hit.reason}`,
      },
    }),
  );
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1]))
  await main();
