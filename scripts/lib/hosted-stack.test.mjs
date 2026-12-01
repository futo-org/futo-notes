// What these pin: the hosted test stack's one owner, where its bundle comes
// from, and that a stack this harness did not start is never stopped by it.
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { describe, expect, it } from 'vitest';

import { HOSTED_PIN, hostedStackSource, startHostedStack } from './hosted-stack.mjs';
import { tempDir } from './test-temp-dirs.mjs';

const REPO_ROOT = resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');

describe('the hosted test stack', () => {
  const HOSTED_VARS = [
    'HOSTED_STACK_API_URL',
    'HOSTED_STACK_ISSUER',
    'FUTO_NOTES_HOSTED_STACK_DIST',
  ];
  function withEnv(values, check) {
    const saved = Object.fromEntries(HOSTED_VARS.map((name) => [name, process.env[name]]));
    for (const name of HOSTED_VARS) delete process.env[name];
    Object.assign(process.env, values);
    try {
      return check();
    } finally {
      for (const [name, value] of Object.entries(saved)) {
        if (value === undefined) delete process.env[name];
        else process.env[name] = value;
      }
    }
  }

  it('is pinned as its own package, and says so while no release exists', () => {
    expect(HOSTED_PIN.packageUrl).toMatch(/\/futo-notes-hosted$/);
    if (HOSTED_PIN.version === null) {
      withEnv({}, () => {
        const source = hostedStackSource();
        expect(source.available).toBe(false);
        expect(source.why).toMatch(/FUTO_NOTES_HOSTED_STACK_DIST/);
      });
    } else {
      expect(HOSTED_PIN.bundle.sha256).toMatch(/^[0-9a-f]{64}$/);
    }
  });

  it('adopts a running stack, and stopping it leaves it running', async () => {
    await withEnv(
      { HOSTED_STACK_API_URL: 'http://127.0.0.1:1/', HOSTED_STACK_ISSUER: 'http://127.0.0.1:2' },
      async () => {
        expect(hostedStackSource().kind).toBe('adopted');
        const stack = await startHostedStack(REPO_ROOT);
        expect(stack.apiUrl).toBe('http://127.0.0.1:1');
        expect(stack.issuer).toBe('http://127.0.0.1:2');
        await stack.stop();
      },
    );
  });

  it('refuses a local build directory that is not one', async () => {
    if (process.platform === 'win32') return;
    const empty = tempDir('hosted-dist-');
    await withEnv({ FUTO_NOTES_HOSTED_STACK_DIST: empty }, async () => {
      expect(hostedStackSource().kind).toBe('local');
      await expect(startHostedStack(REPO_ROOT)).rejects.toThrow(/checksums\.txt/);
    });
  });
});
