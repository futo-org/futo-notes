import { describe, expect, it } from 'vitest';

import {
  codeLinesChanged,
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
});
