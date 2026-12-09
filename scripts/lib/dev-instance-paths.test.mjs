import path from 'node:path';
import { expect, it } from 'vitest';

import { devDataDirectory, devLogFile } from './dev-instance-paths.mjs';

it('gives each checkout its own log, directly in its data dir and so outside its vault', () => {
  const [first, second] = ['/src/futo-notes', '/src/worktrees/feature'];

  expect(devLogFile(first)).not.toBe(devLogFile(second));
  expect(path.dirname(devLogFile(first))).toBe(devDataDirectory(first));
});
