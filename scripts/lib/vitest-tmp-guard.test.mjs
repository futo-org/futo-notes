import { spawnSync } from 'node:child_process';
import { join } from 'node:path';

import { describe, expect, it } from 'vitest';

const TARGET = join(import.meta.dirname, '../__fixtures__/gate-redproofs/tmp-guard-target.mjs');

// Each case runs the real guard over a throwaway vitest project (see the target).
function guardRun(...flags) {
  const result = spawnSync(process.execPath, [TARGET, ...flags], { encoding: 'utf8' });
  return { status: result.status, output: `${result.stdout}${result.stderr}` };
}

describe('vitest-tmp-guard', () => {
  it('passes a run whose tests leave nothing in TMPDIR', () => {
    expect(guardRun().status).toBe(0);
  });

  it('fails a full run that leaks, naming the leaked entry', () => {
    const run = guardRun('--leak');
    expect(run.status).not.toBe(0);
    expect(run.output).toMatch(/Tests leaked 1 temp entry in TMPDIR: seeded-leak-/);
  });

  it('does not fail a -t run for a dir made at import by a file whose afterAll was skipped', () => {
    const run = guardRun('--import-time', '--filter');
    expect(run.status).toBe(0);
    expect(run.output).toMatch(/removed 1 temp entry in TMPDIR: import-time-/);
  });
});
