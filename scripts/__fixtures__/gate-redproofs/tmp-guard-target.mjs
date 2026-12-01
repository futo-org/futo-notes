// Run the real vitest-tmp-guard (scripts/lib/vitest-tmp-guard.mjs) over a tiny
// throwaway vitest project, so the guard is exercised through vitest itself.
//
//   node tmp-guard-target.mjs [--leak] [--import-time] [--filter]
//
//   --leak         a test creates a `seeded-leak-*` temp dir and never removes it.
//                  The proof harness passes this by seeding `tmp-guard-leak.seed`.
//   --import-time  alpha.test.mjs makes a dir at import and removes it in afterAll,
//                  the shape a -t filter leaves behind (afterAll skipped).
//   --filter       run with `-t beta`, which matches nothing in alpha.test.mjs.
//
// Exit code and output are vitest's. Everything created lives under one mkdtemp
// directory that this script removes (that exact path) before exiting.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, mkdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '../../..');
const flags = new Set(process.argv.slice(2));
if (existsSync(join(import.meta.dirname, 'tmp-guard-leak.seed'))) flags.add('--leak');

const project = realpathSync(mkdtempSync(join(tmpdir(), 'tmp-guard-target-')));
try {
  const guard = join(root, 'scripts/lib/vitest-tmp-guard.mjs');
  writeFileSync(
    join(project, 'vitest.config.mjs'),
    `export default { test: { globals: true, globalSetup: [${JSON.stringify(guard)}] } };\n`,
  );
  const alpha = [
    `import { mkdtempSync, rmSync } from 'node:fs';`,
    `import { tmpdir } from 'node:os';`,
    `import { join } from 'node:path';`,
    flags.has('--import-time')
      ? `const dir = mkdtempSync(join(tmpdir(), 'import-time-'));\nafterAll(() => rmSync(dir, { recursive: true, force: true }));`
      : '',
    `it('alpha', () => {`,
    flags.has('--leak') ? `  mkdtempSync(join(tmpdir(), 'seeded-leak-'));` : '',
    `});`,
  ].join('\n');
  mkdirSync(join(project, 'tests'));
  writeFileSync(join(project, 'tests/alpha.test.mjs'), `${alpha}\n`);
  writeFileSync(join(project, 'tests/beta.test.mjs'), `it('beta', () => {});\n`);

  const args = ['run', '--root', project, '--config', join(project, 'vitest.config.mjs')];
  if (flags.has('--filter')) args.push('-t', 'beta');
  const result = spawnSync(join(root, 'node_modules/.bin/vitest'), args, {
    cwd: project,
    encoding: 'utf8',
  });
  process.stdout.write(result.stdout ?? '');
  process.stderr.write(result.stderr ?? '');
  if (result.error) console.error(result.error.message);
  process.exitCode = result.status ?? 1;
} finally {
  rmSync(project, { recursive: true, force: true });
}
