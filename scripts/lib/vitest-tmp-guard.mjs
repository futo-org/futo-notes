// Vitest globalSetup: every test file runs with TMPDIR pointed at one fresh
// directory, and the run fails if anything is still inside it afterwards.
//
// Why: tests that mkdtemp under the OS temp dir and never remove it leaked ~555
// directories per `just check`; they accumulated to ~68,000 and exhausted the
// /tmp tmpfs inode limit, which broke builds machine-wide. The fix for a leak is
// in the test that made it; this guard is what makes the next one fail loudly
// instead of silently filling /tmp.
//
// A run with a test-name filter (`-t`) is the exception: a file with no
// matching test never runs its `afterAll`, so a directory it made at import time
// (the platform mock's root) is left behind through no fault of the test. There
// the guard still removes the leftovers but only warns. A full run stays strict.
//
// Cleanup removes only the guard's own directory (the exact path mkdtemp
// returned), never a computed ancestor. TEMP/TMP are not set: Windows is not a
// target of the vitest suites.
import { mkdtempSync, readdirSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

export default function setup(project) {
  const nameFiltered = project?.vitest?.config?.testNamePattern !== undefined;
  const original = process.env.TMPDIR;
  const guardRoot = mkdtempSync(join(realpathSync(tmpdir()), 'vitest-tmp-guard-'));
  process.env.TMPDIR = guardRoot;

  return function teardown() {
    if (original === undefined) delete process.env.TMPDIR;
    else process.env.TMPDIR = original;
    const leaked = readdirSync(guardRoot).sort();
    rmSync(guardRoot, { recursive: true, force: true });
    if (leaked.length === 0) return;

    const shown = leaked.slice(0, 20).join(', ');
    const more = leaked.length > 20 ? `, … (${leaked.length - 20} more)` : '';
    const entries = `${leaked.length} temp entr${leaked.length === 1 ? 'y' : 'ies'} in TMPDIR: ${shown}${more}`;
    if (nameFiltered) {
      console.warn(
        `vitest-tmp-guard: removed ${entries} (not failing: a -t filter skips the afterAll of files with no matching test).`,
      );
      return;
    }
    throw new Error(
      `Tests leaked ${entries}. ` +
        'Remove each mkdtemp directory in afterEach/afterAll (rmSync the exact path, recursive + force).',
    );
  };
}
