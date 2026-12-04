import { describe, expect, it } from 'vitest';

import { subjectProblem } from './check-commit-msg.mjs';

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
});
