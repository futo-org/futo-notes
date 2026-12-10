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

// Splits a Bash command into simple commands (word arrays), honoring quotes, dropping
// comments and heredoc bodies, so a guard only fires on a command that actually runs —
// not on `rg 'cargo tauri'` or a heredoc that mentions one.
export function simpleCommands(command) {
  const out = [];
  let words = [];
  let word = null;
  let quote = null;
  let heredoc = null;
  const lines = command.split('\n');
  const flushWord = () => {
    if (word !== null) words.push(word);
    word = null;
  };
  const flushCmd = () => {
    flushWord();
    if (words.length) out.push(words);
    words = [];
  };
  for (const line of lines) {
    if (heredoc !== null) {
      if (line.replace(/^\t+/, '') === heredoc) heredoc = null;
      continue;
    }
    const hd = /<<-?\s*(['"]?)([A-Za-z_][\w]*)\1/.exec(line);
    for (let i = 0; i < line.length; i++) {
      const ch = line[i];
      if (quote) {
        if (ch === quote) quote = null;
        else if (ch === '\\' && quote === '"' && i + 1 < line.length) word += line[++i];
        else word += ch;
        continue;
      }
      if (ch === "'" || ch === '"') {
        quote = ch;
        word ??= '';
      } else if (ch === '\\' && i + 1 < line.length) {
        word = (word ?? '') + line[++i];
      } else if (ch === '#' && word === null) {
        break;
      } else if (';&|()'.includes(ch)) {
        flushCmd();
      } else if (/\s/.test(ch)) {
        flushWord();
      } else {
        word = (word ?? '') + ch;
      }
    }
    if (quote) word += '\n';
    else flushCmd();
    if (hd) heredoc = hd[2];
  }
  flushCmd();
  return out;
}

const PREFIXES = new Set(['sudo', 'env', 'exec', 'time', 'command', 'nohup']);
// Shell keywords that precede the command they run: `if git stash; then pkill …; fi`.
const KEYWORDS = new Set(['if', 'then', 'else', 'elif', 'do', 'while', 'until', '!', '{', '}']);
const SHELLS = new Set(['bash', 'sh', 'zsh', 'dash']);

function commandWords(words) {
  let i = 0;
  while (
    i < words.length &&
    (PREFIXES.has(words[i]) || KEYWORDS.has(words[i]) || /^[A-Za-z_]\w*=/.test(words[i]))
  )
    i++;
  return words.slice(i);
}

// git [global options] <subcommand> args…; returns the subcommand, its args and the -C dir.
function gitInvocation(words, cwd) {
  if (words[0] !== 'git') return null;
  let dir = cwd;
  let i = 1;
  while (i < words.length && words[i].startsWith('-')) {
    if (words[i] === '-C') dir = path.resolve(dir, words[++i] ?? '.');
    else if (['-c', '--git-dir', '--work-tree', '--namespace'].includes(words[i])) i++;
    i++;
  }
  return { sub: words[i], args: words.slice(i + 1), dir };
}

const SANCTIONED_TAURI = 'cargo tauri dev --config src-tauri/tauri.prod.conf.json';

function forcePushProblem(args) {
  const flags = args.filter((a) => a.startsWith('-'));
  const refspecs = args.filter((a) => !a.startsWith('-')).slice(1);
  const bare = flags.some((f) => f === '--force' || /^-[a-zA-Z]*f[a-zA-Z]*$/.test(f));
  const plusRef = refspecs.some((r) => r.startsWith('+'));
  const lease = flags.some((f) => f.startsWith('--force-with-lease'));
  const toMain = refspecs.some((r) => /(^|:)(refs\/heads\/)?main$/.test(r.replace(/^\+/, '')));
  if (bare || plusRef) return 'bare';
  if (lease && toMain) return 'main';
  return null;
}

const isKill = (word) => path.basename(word) === 'kill';
// `kill -0 <pid>` only asks whether a process exists.
const kills = (w) =>
  (isKill(w[0]) && w[1] !== '-0') || (w[0] === 'xargs' && w.some((word) => isKill(word)));

export const GUARDS = [
  {
    id: 'cargo-tauri',
    test: (w) => w[0] === 'cargo' && w[1] === 'tauri' && w.join(' ') !== SANCTIONED_TAURI,
    reason:
      'Do not call `cargo tauri` directly: `just tauri-dev` / `just build` own the overlays, dev ids and worktree isolation. Mobile is native (`just ios-native`, `just android-native`); there is no Tauri mobile shell.',
  },
  {
    id: 'stash-in-worktree',
    test: (w, dirs) => {
      const git = gitInvocation(w, dirs[0]);
      if (git?.sub !== 'stash' || ['list', 'show', '-h', '--help'].includes(git.args[0]))
        return false;
      return dirs.some((dir) => isLinkedWorktree(gitInvocation(w, dir).dir));
    },
    reason:
      "Do not `git stash` in a linked worktree: refs/stash is shared by every worktree of this repo, so a pop can restore a parallel lane's work over yours. Commit to your branch (a WIP commit is fine) instead.",
  },
  {
    id: 'kill-by-name',
    test: (w, _cwd, all) =>
      w[0] === 'pkill' ||
      w[0] === 'killall' ||
      // `kill $(pgrep -f vite)`, `pgrep vite | xargs kill`: a name lookup feeding a kill.
      (kills(w) && all.flat().some((word) => /(^|[`(\s])(pgrep|pidof)(\s|`|\)|$)/.test(word))),
    reason:
      'Do not kill processes by name or by a name lookup: `pkill -f vite`, `killall`, `kill $(pgrep …)` reach every checkout on this machine. Terminate by identity: `just qa-target kill`, the PID or process group you started, or a port from `just ports`.',
  },
  {
    id: 'force-push',
    test: (w, dirs) => {
      const git = gitInvocation(w, dirs[0]);
      return git?.sub === 'push' && forcePushProblem(git.args) !== null;
    },
    reason:
      'Use `git push --force-with-lease` on a feature branch, never a bare `--force`/`-f` or a `+refspec`, and never force-push main.',
  },
];

export function verdict(command, cwd) {
  // Directories the next command may run in: a `cd` inside if/while/for may not happen.
  let dirs = [cwd];
  let depth = 0;
  const raws = simpleCommands(command);
  const all = raws.map(commandWords).filter((w) => w.length);
  for (const raw of raws) {
    if (['if', 'while', 'until', 'for', 'case'].includes(raw[0])) depth++;
    if (['fi', 'done', 'esac'].includes(raw[0])) depth = Math.max(0, depth - 1);
    const words = commandWords(raw);
    if (!words.length) continue;
    // `bash -c '…'` / `sh -e -lc '…'` runs its argument: judge that too.
    if (SHELLS.has(words[0])) {
      let i = 1;
      while (i < words.length && words[i].startsWith('-') && !/^-[a-z]*c[a-z]*$/.test(words[i]))
        i++;
      const script = /^-[a-z]*c[a-z]*$/.test(words[i] ?? '') ? words[i + 1] : null;
      for (const dir of script ? dirs : []) {
        const inner = verdict(script, dir);
        if (inner) return inner;
      }
    }
    if (words[0] === 'cd' && words[1]) {
      const to = dirs.map((dir) =>
        path.resolve(dir, words[1].replace(/^~(?=\/|$)/, process.env.HOME ?? '~')),
      );
      dirs = depth > 0 ? [...dirs, ...to] : to;
      continue;
    }
    const hit = GUARDS.find((g) => g.test(words, dirs, all));
    if (hit) return { id: hit.id, reason: hit.reason };
  }
  return null;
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
