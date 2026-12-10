#!/usr/bin/env node
/**
 * The Rust server-backed sync suites, against real servers, in ONE command.
 *
 *   node tests/sync-integration.mjs [-- extra cargo test args]
 *
 * Two families, two DIFFERENT services, and neither can be the other:
 *
 *   - `server_integration` and `sse_live` authenticate through the dev login,
 *     so they need a self-hosted server in DEV mode ($FUTO_TEST_SERVER).
 *   - `hosted_stack` drives the hosted service — OIDC sign-in through
 *     mock-oidc, regions, receipts, billing — so it needs futo-notes-server's
 *     hosted test stack ($HOSTED_STACK_API_URL; scripts/lib/hosted-stack.mjs).
 *     `hosted_agent_pairing` runs against the same stack: agent invites,
 *     redemption and removal on the hosted service.
 *
 * This starts both on this worktree's own slot-derived ports, runs the suites
 * once, and stops what it started. The dev-mode server is the release
 * scripts/lib/sync-server.mjs resolves, started by tests/lib/sync-test-server.mjs.
 *
 * The hosted leg runs only when a stack can be had — a pinned release, a local
 * build (FUTO_NOTES_HOSTED_STACK_DIST) or a running stack
 * (HOSTED_STACK_API_URL + HOSTED_STACK_ISSUER); see scripts/lib/hosted-stack.mjs. When it
 * cannot, the run says so in full and the hosted scenarios stay covered by the
 * in-test stub (`just test-sync`). It is never quietly skipped, and a stack
 * that is asked for and does not come up fails the run.
 */

import { spawn, spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { hostedStackSource, startHostedStack } from '../scripts/lib/hosted-stack.mjs';
import { portsFor } from '../scripts/lib/slot.mjs';
import { startServer } from './lib/sync-test-server.mjs';
import { ensureNextest, syncNextestArgs } from '../scripts/rust-tests.mjs';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

// Everything after a bare `--` (or every argument, when there is none) is
// handed to the test binary — that is how CI passes its `--skip`s.
const argv = process.argv.slice(2);
const extraTestArgs = argv[0] === '--' ? argv.slice(1) : argv;

const running = [];

async function stopEverything() {
  while (running.length) {
    const server = running.pop();
    try {
      await server.stop();
    } catch {
      /* already gone */
    }
  }
}

// Terminate by the PID we started, never by process name: a pattern kill
// reaches every checkout on this machine (docs/rules.md M25).
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    void stopEverything().then(() => process.exit(130));
  });
}

async function main() {
  const nextest = ensureNextest(REPO_ROOT);
  const ports = portsFor(REPO_ROOT);
  const hostedSource = hostedStackSource();

  // Compile first, so neither server sits idle through a cold build — and so a
  // broken build fails in seconds instead of after two server starts.
  console.log('==> building the test binaries');
  const build = spawnSync(
    'cargo',
    [
      'test',
      '-p',
      'futo-notes-sync',
      '--test',
      'server_integration',
      '--test',
      'sse_live',
      '--test',
      'hosted_stack',
      '--test',
      'hosted_agent_pairing',
      '--no-run',
    ],
    { cwd: REPO_ROOT, stdio: 'inherit' },
  );
  if (build.status !== 0) return build.status ?? 1;

  console.log(`==> starting the dev-mode server on ${ports.syncIntegration}`);
  const dev = await startServer(ports.syncIntegration, { mode: 'dev' });
  running.push(dev);
  console.log(`    ${dev.url}  (${dev.source}, pid ${dev.proc.pid}, db under ${dev.dataDir})`);

  let hosted = null;
  if (hostedSource.available) {
    console.log(`==> starting the hosted test stack (${hostedSource.why})`);
    hosted = await startHostedStack(REPO_ROOT, { log: (line) => console.log(`    ${line}`) });
    running.push(hosted);
    console.log(`    ${hosted.apiUrl}  (${hosted.source})`);
  } else {
    // Loud, and specific about what would change it. A reader must never have
    // to guess whether the hosted scenarios ran.
    console.log(
      [
        '',
        '==> hosted scenarios: NOT RUN against the hosted test stack',
        `    ${hostedSource.why}.`,
        '    They still run against the in-test stub:',
        '      just test-sync',
        '',
      ].join('\n'),
    );
  }

  // Shared dev vault: keep the self-hosted cases serial.
  const testArgs = syncNextestArgs({ integration: true, extraTestArgs });
  console.log(`==> ${nextest} ${testArgs.join(' ')}`);
  let status = await run(nextest, testArgs, { FUTO_TEST_SERVER: dev.url });

  if (hosted && status === 0) {
    // Every hosted scenario signs in as its own `sub`, so they need no order.
    const hostedArgs = [
      'test',
      '-p',
      'futo-notes-sync',
      '--test',
      'hosted_stack',
      '--test',
      'hosted_agent_pairing',
      '--',
      '--ignored',
      ...extraTestArgs,
    ];
    console.log(`==> cargo ${hostedArgs.join(' ')}`);
    status = await run('cargo', hostedArgs, {
      HOSTED_STACK_API_URL: hosted.apiUrl,
      HOSTED_STACK_ISSUER: hosted.issuer,
    });
  }

  if (status !== 0) {
    console.error(`\n--- dev-mode server (${dev.url}) said ---\n${dev.log()}`);
  }

  console.log(
    status === 0
      ? hosted
        ? `\nsync integration green: dev-mode against ${dev.source} + the hosted test stack (${hosted.source})`
        : `\nsync integration green: dev-mode only against ${dev.source} — the hosted scenarios did NOT run against the hosted test stack (see above)`
      : '\nsync integration FAILED',
  );
  return status;
}

function run(command, args, env) {
  return new Promise((resolve) => {
    const proc = spawn(command, args, {
      cwd: REPO_ROOT,
      stdio: 'inherit',
      env: { ...process.env, ...env },
    });
    proc.on('close', (code, signal) => resolve(signal ? 1 : (code ?? 1)));
  });
}

// Anything that throws is a FAILED run, never a skipped leg (M11) — hence the
// failing default, which only a clean `main()` replaces.
let exitCode = 1;
try {
  exitCode = await main();
} catch (err) {
  console.error(err instanceof Error ? err.stack : String(err));
} finally {
  await stopEverything();
}
process.exit(exitCode);
