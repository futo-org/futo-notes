// Vitest setup file (runs once per test file, before it) for the mocked platform's
// mkdtemp root from `createNodeFS()`. The mock builds it on first import, which
// some files do from inside a hook or test (`await import('$lib/platform')`),
// where an `afterAll` registered by the mock itself would never run — so the
// cleanup is registered here, before any test file code. See
// scripts/lib/vitest-tmp-guard.mjs for the gate that fails on leaked temp dirs.
//
// A reused worker (`--no-isolate`) keeps the global — and the mock module that
// bound its root — across files. The previous file's cleanup deleted that root,
// so recreate it empty before this file's tests rather than hand them a path
// that no longer exists.
import { afterAll } from 'vitest';

import type { TestPlatformFS } from './nodeFS';

const store = globalThis as unknown as { __futoTestFS?: TestPlatformFS };

store.__futoTestFS?._reset();
afterAll(() => {
  store.__futoTestFS?._cleanup();
});
