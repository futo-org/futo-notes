// Temp directories for vitest files, removed when the file's tests finish.
//
// A test that mkdtemps under the OS temp dir and never removes it leaks one
// directory per run; `just check` once left ~555, which accumulated to ~68,000
// and exhausted the /tmp tmpfs inodes. `vitest-tmp-guard.mjs` fails the run when
// anything is left behind; `tempDir` is the one-line way not to.
//
// Directories are drained by `vitest-cleanup-setup.mjs`, a setup file, because
// that runs (and registers its `afterAll`) for every test file even when a
// worker is reused (`--no-isolate`), and even when `tempDir` is first called from
// inside a test, where registering a hook would be too late. This module imports
// nothing from vitest, so plain Node can import helpers built on it; there, an
// exit hook removes the directories instead.
//
// Cleanup removes only the exact paths `tempDir` returned. The registry lives on
// globalThis so a re-evaluated copy of this module shares it.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const registry = (globalThis[Symbol.for('futo.test-temp-dirs')] ??= {
  dirs: [],
  drainedBySetupFile: false,
  exitHookInstalled: false,
});

/** Remove every directory `tempDir` has made so far. */
export function removeTempDirs() {
  for (const path of registry.dirs.splice(0)) rmSync(path, { recursive: true, force: true });
}

/** Called by the vitest setup file: it, not the exit hook, now owns cleanup. */
export function markTempDirsDrainedBySetupFile() {
  registry.drainedBySetupFile = true;
}

/** A fresh directory `<tmpdir>/<prefix>XXXXXX`, deleted after this file's tests. */
export function tempDir(prefix) {
  const path = mkdtempSync(join(tmpdir(), prefix));
  registry.dirs.push(path);
  if (!registry.drainedBySetupFile && !registry.exitHookInstalled) {
    registry.exitHookInstalled = true;
    process.once('exit', removeTempDirs);
  }
  return path;
}
