// Run under ios-remote's existing worktree lock and QA claim. The stream and
// Puppet stay on Mac loopback, and each uses a port distinct from worktree slots.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { myDevices } from '../qa/my-devices.mjs';
import { freePort, READY, waitForExit } from './preview-shared.mjs';

const [operation, runDir, ...args] = process.argv.slice(2);
const marker = path.join(runDir, 'preview.json');

async function waitUntilReady(stream, port, device) {
  const deadline = Date.now() + 60_000;
  while (Date.now() < deadline && stream.exitCode === null && stream.signalCode === null) {
    try {
      const response = await fetch(`http://127.0.0.1:${port}/api`, {
        signal: AbortSignal.timeout(1500),
      });
      if (response.ok && (await response.json()).device === device) return;
    } catch {
      // serve-sim has not bound its port yet.
    }
    await delay(250);
  }
  throw new Error('serve-sim did not serve the claimed iPhone simulator');
}

function assertClaim(device) {
  const claims = myDevices(process.cwd()).filter(({ platform }) => platform === 'ios');
  if (claims.length !== 1 || claims[0].id !== device || claims[0].fresh)
    throw new Error('The preview no longer owns its simulator. Restart just ios-preview.');
}

// Slot collisions are allowed for managed remote worktrees. Verify the
// listener actually belongs to the app installed on this simulator.
function ownsListener(port, appPath) {
  const listeners = spawnSync('/usr/sbin/lsof', ['-nP', `-tiTCP:${port}`, '-sTCP:LISTEN'], {
    encoding: 'utf8',
    timeout: 3000,
  });
  if (listeners.error) throw listeners.error;
  if (listeners.status === 1 && !listeners.stdout) return false;
  const pid = listeners.stdout.trim();
  if (listeners.status === 0 && /^\d+$/.test(pid)) {
    const executable = execFileSync('ps', ['-p', pid, '-o', 'comm='], { encoding: 'utf8' });
    if (executable.trim().startsWith(`${appPath}/`)) return true;
  }
  throw new Error('The Puppet port belongs to another process. Restart just ios-preview.');
}

async function preview() {
  const device = process.env.SIM;
  assertClaim(device);
  const puppetPort = await freePort();
  const env = { ...process.env, FUTO_PUPPET_PORT: String(puppetPort), FUTO_PUPPET_TARGET: 'ios' };
  delete env.FUTO_PUPPET_SESSION;
  if (process.arch === 'arm64') env.FUTO_IOS_SIM_ARM64_ONLY = '1';
  const build = spawnSync('just', ['ios-native'], { env, stdio: 'inherit' });
  if (build.error) throw build.error;
  if (build.status !== 0) return build.status ?? 1;

  const appPath = execFileSync(
    'xcrun',
    ['simctl', 'get_app_container', device, 'com.futo.notes.dev', 'app'],
    {
      encoding: 'utf8',
      timeout: 8000,
    },
  ).trim();
  const deadline = Date.now() + 10_000;
  while (!ownsListener(puppetPort, appPath)) {
    if (Date.now() >= deadline)
      throw new Error('The preview app did not start its Puppet listener');
    await delay(200);
  }
  const probe = spawnSync('just', ['puppet', 'state'], {
    env,
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  if (probe.error) throw probe.error;
  if (probe.status !== 0) return probe.status ?? 1;

  const port = await freePort();
  const stream = spawn(
    'pnpm',
    [
      'exec',
      'serve-sim',
      '--host',
      '127.0.0.1',
      '--port',
      String(port),
      '--panes',
      'none',
      '--fit',
      '--exit-on-simulator-shutdown',
      device,
    ],
    { stdio: ['ignore', 'inherit', 'inherit'] },
  );
  const exited = waitForExit(stream);
  let stopping = false;
  const stop = () => {
    stopping = true;
    rmSync(marker, { force: true });
    stream.kill('SIGTERM');
  };
  process.on('SIGTERM', stop);
  process.on('SIGINT', stop);
  try {
    await Promise.race([
      waitUntilReady(stream, port, device),
      exited.then(() => {
        if (!stopping) throw new Error('serve-sim exited before the preview was ready');
      }),
    ]);
    if (!stopping) {
      const session = { device, port, puppetPort };
      writeFileSync(marker, JSON.stringify({ ...session, appPath }), { mode: 0o600, flag: 'wx' });
      console.log(READY + JSON.stringify(session));
    }
    const result = await exited;
    return stopping ? 143 : (result.code ?? 1);
  } finally {
    rmSync(marker, { force: true });
    if (stream.exitCode === null && stream.signalCode === null) {
      stream.kill('SIGTERM');
      await exited;
    }
  }
}

function puppet([device, port, ...command]) {
  let active;
  try {
    active = JSON.parse(readFileSync(marker, 'utf8'));
  } catch {
    throw new Error('The iOS preview ended. Restart just ios-preview.');
  }
  if (active.device !== device || String(active.puppetPort) !== port)
    throw new Error('The iOS preview no longer matches this session. Restart just ios-preview.');
  assertClaim(device);
  ownsListener(port, active.appPath);
  const env = { ...process.env, FUTO_PUPPET_PORT: port, FUTO_PUPPET_TARGET: 'ios' };
  delete env.FUTO_PUPPET_SESSION;
  const result = spawnSync('just', ['puppet', ...command], { env, stdio: 'inherit' });
  if (result.error) throw result.error;
  return result.status ?? 1;
}

try {
  process.exitCode = operation === 'start' ? await preview() : puppet(args);
} catch (error) {
  console.error(`ios-preview: ${error.message}`);
  process.exitCode = 1;
}
