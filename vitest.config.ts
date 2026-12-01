import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import path from 'path';
import { UNIT_TEST_MAX_WORKERS } from './scripts/lib/test-worker-budget.mjs';
import { portsFor } from './scripts/lib/slot.mjs';

const nodeDefinesWebStorage =
  Object.getOwnPropertyDescriptor(globalThis, 'localStorage') !== undefined;

export default defineConfig({
  plugins: [svelte({ hot: false })],
  test: {
    // One `vitest run` covers the app (this config) and the editor package
    // (its own config), so `just test-unit <path>` reaches either.
    projects: [{ extends: true, test: { name: 'app' } }, 'packages/editor'],
    env: { VITE_DEV_CRASHLOG_PORT: String(portsFor(import.meta.dirname).crashlog) },
    globals: true,
    // Fresh TMPDIR per run; fails the run if a test leaves temp entries behind.
    globalSetup: ['./scripts/lib/vitest-tmp-guard.mjs'],
    setupFiles: [
      './scripts/lib/vitest-cleanup-setup.mjs',
      './src/lib/platform/__test__/cleanupTestFS.ts',
    ],
    include: [
      'src/**/*.test.ts',
      'scripts/**/*.test.mjs',
      'tests/lib/**/*.test.mjs',
      // Throwaway probes and benchmarks. vitest's `include` is a filter even
      // when you pass an explicit path, so a scratch file outside these globs
      // could not be run at all — the workarounds were a custom config plus a
      // node_modules symlink, or copying the file into src/ and remembering to
      // delete it, which risks landing a stray test (M16). scratch/ is
      // gitignored, so a probe here can run and cannot be committed by accident
      // (pc_907152864548).
      'scratch/**/*.test.{ts,mjs}',
    ],
    mockReset: true,
    // Newer Node releases install an experimental localStorage getter that
    // shadows jsdom and returns undefined without --localstorage-file. Disable
    // only that Node-owned global in workers so jsdom can install its storage.
    execArgv: nodeDefinesWebStorage ? ['--no-experimental-webstorage'] : [],
    environmentOptions: {
      // Give jsdom a non-opaque origin so Web Storage exists consistently.
      // Node 26 exposes its own disabled localStorage global unless launched
      // with --localstorage-file; an explicit jsdom URL keeps tests bound to
      // the browser-compatible implementation instead.
      jsdom: { url: 'http://localhost/' },
    },
    server: { deps: { inline: [/^svelte/] } },
    // Local native builds and peer worktrees compete for the same resources
    // as CI jobs. Keep the same bounded process pool in both environments.
    maxWorkers: UNIT_TEST_MAX_WORKERS,
  },
  resolve: {
    // 'browser' picks svelte's index-client.js (where `mount` lives) for
    // jsdom-environment tests; without it tests pull the SSR build and
    // hit `mount(...) is not available on the server`.
    conditions: ['browser'],
    alias: {
      $lib: path.resolve(import.meta.dirname, './src/lib'),
      $app: path.resolve(import.meta.dirname, './src/app'),
      $features: path.resolve(import.meta.dirname, './src/features'),
      $shared: path.resolve(import.meta.dirname, './src/shared'),
      '@': path.resolve(import.meta.dirname, './'),
      '@futo-notes/editor': path.resolve(import.meta.dirname, './packages/editor/src'),
    },
  },
});
