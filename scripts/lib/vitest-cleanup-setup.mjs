// Vitest setup file (runs once per test file, before it): removes the directories
// `tempDir()` made once the file's tests finish. See test-temp-dirs.mjs.
import { afterAll } from 'vitest';

import { markTempDirsDrainedBySetupFile, removeTempDirs } from './test-temp-dirs.mjs';

markTempDirsDrainedBySetupFile();
afterAll(removeTempDirs);
