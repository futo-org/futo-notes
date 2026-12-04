import { describe, expect, it } from 'vitest';

import { codeLinesChanged, subjectProblem, verifiedProblem } from './check-commit-msg.mjs';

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
});
