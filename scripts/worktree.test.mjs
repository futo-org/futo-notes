import { expect, it, vi } from 'vitest';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// Subprocess-driven file: each case runs real git worktree commands against a scratch repo. The 5s default went red on loaded
// CI runners (audit 2026-11), so the file timeout is set to 30s to cover that bound.
vi.setConfig({ testTimeout: 30_000 });

it('creates a worktree from a bare name with the same flags as new', () => {
  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'futo-wt-'));
  const repo = path.join(scratch, 'notes');
  fs.mkdirSync(repo);
  const git = (args) => {
    const result = spawnSync('git', args, { cwd: repo, encoding: 'utf8' });
    expect(result.status, result.stderr).toBe(0);
    return result.stdout;
  };
  const run = (...args) =>
    spawnSync(
      process.execPath,
      [fileURLToPath(new URL('./worktree.mjs', import.meta.url)), ...args],
      { cwd: repo, encoding: 'utf8' },
    );
  try {
    git(['init', '-b', 'main']);
    git([
      '-c',
      'user.name=Test',
      '-c',
      'user.email=test@example.com',
      'commit',
      '--allow-empty',
      '-m',
      'initial',
    ]);
    for (const args of [['icons'], ['new', 'explicit']]) {
      const name = args.at(-1);
      const result = run(
        ...args,
        '--base',
        'main',
        '--branch',
        `feat/${name}`,
        '--no-install',
        '--no-target',
      );
      expect(result.status, result.stderr).toBe(0);
      expect(fs.existsSync(path.join(scratch, `notes-${name}`, '.git'))).toBe(true);
      expect(git(['worktree', 'list', '--porcelain'])).toContain(`branch refs/heads/feat/${name}`);
    }
    expect(run('list').status).toBe(0);
    expect(run('gc', '--no-fetch').status).toBe(0);
    expect(run().status).toBe(2);
    expect(run('--bogus').status).not.toBe(0);
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
});

function withRemoteRepo(check) {
  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'futo-wt-refs-'));
  const repo = path.join(scratch, 'notes');
  const remote = path.join(scratch, 'origin.git');
  fs.mkdirSync(repo);
  const env = { ...process.env, GIT_CONFIG_GLOBAL: os.devNull, GIT_CONFIG_NOSYSTEM: '1' };
  const git = (...args) => {
    const result = spawnSync('git', args, { cwd: repo, encoding: 'utf8', env });
    expect(result.status, result.stderr).toBe(0);
    return result.stdout.trim();
  };
  const create = (base) =>
    spawnSync(
      process.execPath,
      [
        fileURLToPath(new URL('./worktree.mjs', import.meta.url)),
        'new',
        'review',
        '--base',
        base,
        '--no-install',
        '--no-target',
      ],
      { cwd: repo, encoding: 'utf8', env },
    );
  const commit = () => {
    git(
      '-c',
      'user.name=Test',
      '-c',
      'user.email=test@example.com',
      'commit',
      '--allow-empty',
      '-m',
      'fixture',
    );
    return git('rev-parse', 'HEAD');
  };
  const expectCreated = (base, head) => {
    const result = create(base);
    expect(result.status, result.stderr).toBe(0);
    expect(git('-C', path.join(scratch, 'notes-review'), 'rev-parse', 'HEAD')).toBe(head);
  };
  try {
    git('init', '-b', 'main');
    git('init', '--bare', remote);
    git('remote', 'add', 'origin', remote);
    const initial = commit();
    git('push', 'origin', 'main');
    check({ git, create, commit, expectCreated, initial, remote, repo, scratch, env });
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

it('reports pushed and idle worktrees, removes idle dirty ones, and keeps recent dirty or locked worktrees during apply', () => {
  withRemoteRepo(({ git, commit, repo, scratch, env }) => {
    const dayMs = 24 * 60 * 60 * 1000;
    const now = Math.floor(Date.now() / 1000) * 1000 + 30 * dayMs;
    const cutoff = new Date(now - 15 * dayMs);
    const recent = new Date(now - 15 * dayMs + 1000);
    const home = path.join(scratch, 'home');
    fs.mkdirSync(home);

    fs.writeFileSync(path.join(repo, '.gitignore'), 'target/\n');
    fs.writeFileSync(path.join(repo, 'note.md'), 'initial\n');
    git('add', '.');
    const base = commit();
    git('push', 'origin', 'main');

    function addWorktree(name, editedAt, start = base) {
      const dir = path.join(scratch, name);
      git('worktree', 'add', '-b', name, dir, start);
      fs.utimesSync(path.join(dir, 'note.md'), editedAt, editedAt);
      return dir;
    }

    const pushed = addWorktree('pushed', recent);
    git(
      '-C',
      pushed,
      '-c',
      'user.name=Test',
      '-c',
      'user.email=test@example.com',
      'commit',
      '--allow-empty',
      '-m',
      'pushed topic',
    );
    const backup = path.join(scratch, 'backup.git');
    git('init', '--bare', backup);
    git('remote', 'add', 'backup', backup);
    git('push', 'backup', 'pushed:published');
    git('update-ref', '-d', 'refs/remotes/backup/published');

    const recentDirty = addWorktree('recent-dirty', cutoff, 'pushed');
    const draft = path.join(recentDirty, ' draft.md');
    fs.writeFileSync(draft, 'an untracked edit\n');
    fs.utimesSync(draft, recent, recent);

    const idleDirty = addWorktree('idle-dirty', cutoff);
    const note = path.join(idleDirty, 'note.md');
    fs.writeFileSync(note, 'an uncommitted edit\n');
    fs.utimesSync(note, cutoff, cutoff);
    const build = path.join(idleDirty, 'target');
    fs.mkdirSync(build);
    fs.utimesSync(build, recent, recent);

    const deleted = addWorktree('recent-deletion', cutoff);
    git('-C', deleted, 'rm', 'note.md');
    fs.utimesSync(deleted, recent, recent);

    const unpushed = commit();
    fs.utimesSync(path.join(repo, 'note.md'), cutoff, cutoff);
    addWorktree('recent-unpushed', recent, unpushed);
    const idleClean = addWorktree('idle-clean', cutoff, unpushed);
    const locked = addWorktree('idle-locked', cutoff, unpushed);
    git('worktree', 'lock', '--reason', 'fixture lock', locked);

    function gc(...flags) {
      const result = spawnSync(
        process.execPath,
        [
          '--import',
          `data:text/javascript,Date.now=()=>${now}`,
          fileURLToPath(new URL('./worktree.mjs', import.meta.url)),
          'gc',
          ...flags,
        ],
        { cwd: repo, env: { ...env, HOME: home }, encoding: 'utf8' },
      );
      expect(result.status, result.stderr).toBe(0);
      return result.stdout;
    }

    const report = JSON.parse(gc('--json'));
    expect(report.idleDays).toBe(15);
    expect(report.matches.map((row) => row.branch).sort()).toEqual([
      'idle-clean',
      'idle-dirty',
      'idle-locked',
      'main',
      'pushed',
    ]);
    expect(report.matches).toContainEqual(
      expect.objectContaining({ branch: 'pushed', pushed: true, idle: false }),
    );
    expect(report.matches).toContainEqual(
      expect.objectContaining({
        branch: 'idle-dirty',
        pushed: false,
        idle: true,
        protectedBy: null,
        candidate: true,
      }),
    );
    expect(report.matches).toContainEqual(
      expect.objectContaining({ branch: 'main', idle: true, protectedBy: 'primary' }),
    );
    expect(report.candidates.map((row) => row.branch).sort()).toEqual(['idle-clean', 'idle-dirty']);
    expect(fs.existsSync(idleClean)).toBe(true);

    const output = gc('--no-fetch');
    expect(output).toMatch(/idle 15d .*remove .*idle-dirty/);
    expect(output).toMatch(/pushed .*keep .*pushed/);
    expect(output).toContain(
      'Currently protected across all worktrees — 1 primary, 1 locked, 2 dirty',
    );
    expect(
      JSON.parse(gc('--json', '--no-fetch', '--idle-days', '16')).matches.map((row) => row.branch),
    ).toEqual(['pushed']);

    gc('--apply', '--no-fetch');
    expect(fs.existsSync(idleClean)).toBe(false);
    expect(git('rev-parse', 'idle-clean')).toBe(unpushed);
    expect(fs.existsSync(idleDirty)).toBe(false);
    expect(fs.existsSync(recentDirty)).toBe(true);
    expect(fs.existsSync(locked)).toBe(true);
    expect(fs.existsSync(pushed)).toBe(true);
  });
});

it('creates a worktree from an already-fetched merge-request ref', () => {
  withRemoteRepo(({ git, expectCreated, initial }) => {
    git('push', 'origin', 'HEAD:refs/merge-requests/448/head');
    git('fetch', 'origin', 'refs/merge-requests/448/head:refs/remotes/origin/mr-448');
    expectCreated('origin/mr-448', initial);
  });
});

it('creates from an explicit local remote-tracking ref while offline', () => {
  withRemoteRepo(({ git, expectCreated, initial, scratch }) => {
    git('remote', 'set-url', 'origin', path.join(scratch, 'missing.git'));
    expectCreated('refs/remotes/origin/main', initial);
  });
});

it.each(['claude/topic', 'origin/topic', 'refs/heads/claude/topic'])(
  'creates a worktree from the local branch %s',
  (base) => {
    withRemoteRepo(({ git, expectCreated, initial }) => {
      git('branch', base.replace(/^refs\/heads\//, ''));
      expectCreated(base, initial);
    });
  },
);

it('preserves the local branch when its short name also names a remote-tracking ref', () => {
  withRemoteRepo(({ git, commit, expectCreated }) => {
    const local = commit();
    git('branch', 'origin/main', local);
    expectCreated('origin/main', local);
  });
});

it('preserves the local tag when its short name also names a remote-tracking ref', () => {
  withRemoteRepo(({ git, commit, expectCreated }) => {
    const local = commit();
    git('tag', 'origin/main', local);
    expectCreated('origin/main', local);
  });
});

it('fails clearly when the short base names both a local branch and a local tag', () => {
  withRemoteRepo(({ git, commit, create, scratch }) => {
    git('branch', 'topic', commit());
    git('tag', 'topic', 'HEAD~1');
    const result = create('topic');
    expect(result.status).not.toBe(0);
    expect(result.stderr).toContain('ambiguous');
    expect(fs.existsSync(path.join(scratch, 'notes-review'))).toBe(false);
  });
});

it.each(['origin/main', 'origin/mr-448'])(
  'refreshes a real remote branch %s before creating',
  (base) => {
    withRemoteRepo(({ git, commit, expectCreated }) => {
      const branch = base.slice('origin/'.length);
      git('push', 'origin', `HEAD:refs/heads/${branch}`);
      const latest = commit();
      git('push', 'origin', `HEAD:refs/heads/${branch}`);
      // Restore the tracking ref to prove that the CLI refreshes it.
      git('update-ref', `refs/remotes/${base}`, 'HEAD~1');
      expectCreated(base, latest);
    });
  },
);

it.each(['origin', 'team/origin'])(
  'refreshes the target branch of the %s/HEAD remote alias',
  (remote) => {
    withRemoteRepo(({ git, commit, expectCreated }) => {
      if (remote !== 'origin') git('remote', 'rename', 'origin', remote);
      git('symbolic-ref', `refs/remotes/${remote}/HEAD`, `refs/remotes/${remote}/main`);
      const latest = commit();
      git('push', remote, 'main');
      git('update-ref', `refs/remotes/${remote}/main`, 'HEAD~1');
      expectCreated(`${remote}/HEAD`, latest);
    });
  },
);

it('does not create from a stale tracking ref when its remote branch was deleted', () => {
  withRemoteRepo(({ git, create, scratch }) => {
    git('push', 'origin', '--delete', 'main');
    git('update-ref', 'refs/remotes/origin/main', 'HEAD');
    const result = create('origin/main');
    expect(result.status).not.toBe(0);
    expect(result.stderr).toMatch(/refs\/heads\/main|remote ref main/);
    expect(fs.existsSync(path.join(scratch, 'notes-review'))).toBe(false);
  });
});

it('does not create from a stale tracking ref when the remote cannot be reached', () => {
  withRemoteRepo(({ git, create, scratch }) => {
    git('remote', 'set-url', 'origin', path.join(scratch, 'missing.git'));
    const result = create('origin/main');
    expect(result.status).not.toBe(0);
    expect(result.stderr).toContain('does not appear to be a git repository');
    expect(fs.existsSync(path.join(scratch, 'notes-review'))).toBe(false);
  });
});

it('fails when fetching a remote branch fails after a successful probe', () => {
  withRemoteRepo(({ git, create, scratch }) => {
    const uploadPack = path.join(scratch, 'upload-pack');
    fs.writeFileSync(
      uploadPack,
      '#!/bin/sh\n' +
        'if [ -f "$0.used" ]; then echo "fixture fetch failed" >&2; exit 1; fi\n' +
        'touch "$0.used"\n' +
        'exec git-upload-pack "$@"\n',
      { mode: 0o755 },
    );
    git('config', 'remote.origin.uploadpack', uploadPack);
    const result = create('origin/main');
    expect(result.status).not.toBe(0);
    expect(result.stderr).toContain('fetching origin/main');
    expect(result.stderr).toContain('fixture fetch failed');
    expect(fs.existsSync(path.join(scratch, 'notes-review'))).toBe(false);
  });
});
