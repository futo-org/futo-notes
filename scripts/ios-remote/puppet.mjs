// Dispatch Puppet through the live preview's SSH master. The Mac still owns
// toolchain setup, the device claim, input, receipts and screenshot capture.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { shQuote } from '../remote-test/remote-env.mjs';
import { macEnvironment } from './scripts.mjs';

export function remotePuppet(root, id, target, args) {
  if (target !== 'ios') throw new Error('FUTO_PUPPET_SESSION requires FUTO_PUPPET_TARGET=ios');
  if (!/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(id))
    throw new Error('Invalid iOS preview session ID. Use the command printed by just ios-preview.');
  let session;
  try {
    session = JSON.parse(
      readFileSync(path.join(root, '.puppet/ios-preview', `${id}.json`), 'utf8'),
    );
  } catch {
    throw new Error(
      'No active iOS preview with that ID in this checkout. Restart just ios-preview.',
    );
  }
  const { host, socket, remote, device, puppetPort, pin } = session;
  if (!existsSync(socket))
    throw new Error('The preview SSH connection closed. Restart just ios-preview.');
  // Disable direct SSH fallback if the preview's control socket disappears.
  const flags = ['-o', `ControlPath=${socket}`, '-o', 'ProxyCommand=false', '-o', 'BatchMode=yes'];
  const program = `set -e\n${macEnvironment(pin)}cd ${shQuote(remote.remoteDir)}\nexec node scripts/ios-remote/preview-mac.mjs "$@"`;
  const command = [
    'bash',
    '-c',
    program,
    'bash',
    'puppet',
    remote.runDir,
    device,
    puppetPort,
    ...args,
  ]
    .map(shQuote)
    .join(' ');
  const screenshot = args.length === 1 && args[0] === 'screenshot';
  const result = spawnSync('ssh', ['-T', ...flags, '--', host, command], {
    encoding: 'utf8',
    timeout: 150_000,
    stdio: ['ignore', screenshot ? 'pipe' : 'inherit', 'inherit'],
  });
  if (result.error) throw result.error;
  if (result.status === 255)
    throw new Error('The preview SSH connection closed. Restart just ios-preview.');
  if (!screenshot || result.status !== 0) {
    if (screenshot) process.stdout.write(result.stdout);
    return result.status ?? 1;
  }

  const captured = result.stdout.match(/^screenshot (.+\.png) · (\d+×\d+ px) · /m);
  if (
    !captured ||
    path.posix.dirname(captured[1]) !== path.posix.join(remote.remoteDir, '.puppet/screens') ||
    !/^ios-\d+\.png$/.test(path.posix.basename(captured[1]))
  )
    throw new Error('Puppet did not return a screenshot in the Mac worktree');
  const dir = path.join(root, '.puppet/screens');
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const local = path.join(dir, `remote-${id}-${path.posix.basename(captured[1])}`);
  const copy = spawnSync('scp', ['-q', ...flags, '--', `${host}:${captured[1]}`, local], {
    stdio: 'inherit',
    timeout: 15000,
  });
  if (copy.error) throw copy.error;
  if (copy.status !== 0) return copy.status ?? 1;
  console.log(`screenshot ${local} · ${captured[2]} · open it with Read`);
  return 0;
}

if (import.meta.main) {
  try {
    const root = fileURLToPath(new URL('../../', import.meta.url));
    process.exitCode = remotePuppet(
      root,
      process.env.FUTO_PUPPET_SESSION,
      process.env.FUTO_PUPPET_TARGET,
      process.argv.slice(2),
    );
  } catch (error) {
    console.error(`puppet: ${error.message}`);
    process.exitCode = 1;
  }
}
