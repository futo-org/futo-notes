import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import {
  codeLinesChanged,
  isAmend,
  specFacts,
  specProblem,
  subjectProblem,
  verifiedProblem,
} from './check-commit-msg.mjs';

describe('check-commit-msg', () => {
  it('accepts the house format, with or without a scope', () => {
    for (const ok of [
      'fix(sync): a dropped stream no longer toasts',
      'ci: drop the schedule-only rules',
      'feat(desktop-editor)!: change the API',
      'Revert "fix(ios): x"',
      'Merge branch main',
      '# comment line\n\nfix(ios): x',
    ]) {
      expect(subjectProblem(ok), ok).toBeNull();
    }
  });

  it('refuses free-form and unknown types', () => {
    for (const bad of [
      'more papercuts',
      'debug(android): log',
      'Fix(sync): x',
      'fix(sync):x',
      '',
    ]) {
      expect(subjectProblem(bad), bad).not.toBeNull();
    }
  });

  it('asks a nontrivial code commit for a Verified line', () => {
    expect(verifiedProblem('fix(sync): x\n\nbody', 40)).not.toBeNull();
    expect(verifiedProblem('fix(sync): x\n\nbody\nVerified: just check (ok)', 40)).toBeNull();
    expect(verifiedProblem('fix(sync): x', 20)).toBeNull();
    expect(verifiedProblem('docs(spec): x', 400)).toBeNull();
    expect(
      codeLinesChanged(
        '10\t5\tsrc/a.ts\n100\t0\tdocs/spec/x.md\n-\t-\timg.bin\n3\t3\tlanguages/en.json',
      ),
    ).toBe(15);
  });

  it('asks a behavior change to touch docs/spec or say why not', () => {
    const facts = specFacts(
      '30\t5\tcrates/futo-notes-sync/src/sync/push/mod.rs\n40\t0\tcrates/futo-notes-sync/src/sync/tests/x.rs',
    );
    expect(facts).toEqual({ productLines: 35, specTouched: false });
    expect(specProblem('fix(sync): x\n\nVerified: ok', facts)).not.toBeNull();
    expect(
      specProblem('fix(sync): x\n\nSpec: unchanged — sync.md already says so', facts),
    ).toBeNull();
    expect(
      specProblem('fix(sync): x', specFacts('30\t5\tsrc/a.ts\n2\t0\tdocs/spec/sync.md')),
    ).toBeNull();
    expect(specProblem('refactor(sync): x', facts)).toBeNull();
    expect(specProblem('fix(ci): x', specFacts('90\t1\tscripts/a.mjs'))).toBeNull();
  });

  it('reads a path that contains a tab', () => {
    expect(specFacts('30\t0\tsrc/a\tb.ts')).toEqual({ productLines: 30, specTouched: false });
  });

  it('recognises an amend from the git commit command line', () => {
    expect(isAmend('git commit -q --amend -m x')).toBe(true);
    expect(isAmend('/usr/libexec/git-core/git commit --amend --no-gpg-sign -e --allow-empty')).toBe(
      true,
    );
    expect(isAmend('git commit -qam x')).toBe(false);
    expect(isAmend(['git', 'commit', '-m', 'fix(x): document --amend usage'])).toBe(false);
    expect(isAmend(['git', 'commit', '-qm', '--amend'])).toBe(false);
    expect(isAmend(['git', 'commit', '-q', '--amend', '--no-edit'])).toBe(true);
  });
});

describe('check-commit-msg as the commit-msg hook', () => {
  const script = path.join(path.dirname(fileURLToPath(import.meta.url)), 'check-commit-msg.mjs');
  let repo;
  const git = (...args) =>
    spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...args], {
      cwd: repo,
      encoding: 'utf8',
    });
  const write = (file, lines) => {
    fs.mkdirSync(path.dirname(path.join(repo, file)), { recursive: true });
    fs.writeFileSync(
      path.join(repo, file),
      Array.from({ length: lines }, (_, i) => `line ${i}`).join('\n') + '\n',
    );
  };

  beforeEach(() => {
    repo = fs.mkdtempSync(path.join(os.tmpdir(), 'commit-msg-'));
    execFileSync('git', ['init', '-q'], { cwd: repo });
    fs.mkdirSync(path.join(repo, 'hooks'));
    fs.writeFileSync(
      path.join(repo, 'hooks', 'commit-msg'),
      `#!/bin/sh\nexec node ${JSON.stringify(script)} "$1"\n`,
      { mode: 0o755 },
    );
    execFileSync('git', ['config', 'core.hooksPath', 'hooks'], { cwd: repo });
    write('README.md', 1);
    git('add', '-A');
    expect(git('commit', '-qm', 'docs: start').status).toBe(0);
  });
  afterEach(() => fs.rmSync(repo, { recursive: true, force: true }));

  it('checks an amend against the parent, so it cannot drop the trailers', () => {
    write('src/a.ts', 30);
    git('add', '-A');
    expect(git('commit', '-qm', 'fix(x): y\n\nVerified: ok\nSpec: unchanged').status).toBe(0);
    const amended = git('commit', '-q', '--amend', '-m', 'fix(x): y');
    expect(amended.status).toBe(1);
    expect(amended.stderr).toContain('Verified:');
  });

  it('counts a docs file renamed into product code', () => {
    write('docs/notes.txt', 30);
    git('add', '-A');
    git('commit', '-qm', 'docs: notes');
    fs.mkdirSync(path.join(repo, 'src'));
    expect(git('mv', 'docs/notes.txt', 'src/notes.ts').status).toBe(0);
    const moved = git('commit', '-qm', 'fix(x): y\n\nVerified: ok');
    expect(moved.status).toBe(1);
    expect(moved.stderr).toContain('docs/spec/');
  });

  it('does not take a message that mentions --amend for an amend', () => {
    write('src/a.ts', 30);
    git('add', '-A');
    expect(git('commit', '-qm', 'fix(x): y\n\nVerified: ok\nSpec: unchanged').status).toBe(0);
    // Read as an amend, this empty commit would be measured against HEAD^ (30 code lines).
    const result = git('commit', '--allow-empty', '-qm', 'fix(x): document --amend usage');
    expect(result.status).toBe(0);
  });

  it('counts product code at a non-ASCII path', () => {
    write('src/café.ts', 30);
    git('add', '-A');
    const result = git('commit', '-qm', 'fix(x): y\n\nVerified: ok');
    expect(result.status).toBe(1);
    expect(result.stderr).toContain('docs/spec/');
  });
});
