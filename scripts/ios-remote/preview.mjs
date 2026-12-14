// Own the SSH connection, Simulator window and Puppet attachment for one preview.
import { spawn, spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { freePort, READY, waitForExit } from './preview-shared.mjs';

export function checkViewer() {
  const result = spawnSync('python3', [
    '-c',
    'from PySide6.QtWebEngineWidgets import QWebEngineView',
  ]);
  if (result.status !== 0)
    throw new Error(
      'The simulator window needs Python PySide6 with Qt WebEngine. Use --headless to start without a window.',
    );
}

export async function runPreview({ root, sshArgs, command, remote, pin, headless, onStarted }) {
  const id = randomUUID();
  const scratch = mkdtempSync(path.join(tmpdir(), 'futo-ios-preview-'));
  const socket = path.join(scratch, 'ssh');
  const dir = path.join(root, '.puppet/ios-preview');
  const sessionFile = path.join(dir, `${id}.json`);
  let ssh;
  let exited;
  let viewer;
  let viewerCode = 0;
  let heartbeat;
  let stopDeadline;
  let stopping = false;
  const stop = () => {
    if (stopping) return;
    stopping = true;
    clearInterval(heartbeat);
    rmSync(sessionFile, { force: true });
    ssh?.stdin.end();
    viewer?.kill('SIGTERM');
    stopDeadline = setTimeout(() => ssh?.kill('SIGKILL'), 60_000);
    stopDeadline.unref();
  };
  const interrupt = () => {
    if (stopping) ssh?.kill('SIGKILL');
    else stop();
  };
  process.on('SIGINT', interrupt);
  process.on('SIGTERM', interrupt);
  try {
    ssh = spawn('ssh', ['-M', '-S', socket, '-o', 'ControlPersist=no', ...sshArgs, command], {
      stdio: ['pipe', 'pipe', 'inherit'],
      detached: true,
    });
    ssh.once('spawn', onStarted);
    ssh.stdin.on('error', stop);
    heartbeat = setInterval(() => ssh.stdin.write('alive\n'), 10_000);
    exited = waitForExit(ssh).catch((error) => ({ error }));
    const host = sshArgs.at(-1);
    for await (const line of createInterface({ input: ssh.stdout, crlfDelay: Infinity })) {
      if (!line.startsWith(READY)) {
        console.log(line);
        continue;
      }
      if (stopping) continue;
      const { device, port, puppetPort } = JSON.parse(line.slice(READY.length));
      if (!/^[0-9a-f-]{36}$/i.test(device) || ![port, puppetPort].every(validPort))
        throw new Error('The Mac returned an invalid preview address');
      const localPort = await freePort();
      const forward = spawnSync(
        'ssh',
        [
          '-S',
          socket,
          '-O',
          'forward',
          '-o',
          'ExitOnForwardFailure=yes',
          '-L',
          `127.0.0.1:${localPort}:127.0.0.1:${port}`,
          host,
        ],
        { stdio: 'inherit', timeout: 8000 },
      );
      if (forward.status !== 0) throw new Error('Could not forward the simulator stream');
      const url = `http://127.0.0.1:${localPort}`;
      const reply = await fetch(`${url}/api`, { signal: AbortSignal.timeout(5000) });
      if (!reply.ok || (await reply.json()).device !== device)
        throw new Error('The forwarded stream does not match the claimed simulator');
      if (stopping) continue;
      mkdirSync(dir, { recursive: true, mode: 0o700 });
      writeFileSync(
        sessionFile,
        JSON.stringify({ host, socket, remote, device, puppetPort, pin }),
        {
          mode: 0o600,
          flag: 'wx',
        },
      );
      console.log(`iPhone simulator ${device} · ${url}`);
      console.log(`FUTO_PUPPET_TARGET=ios FUTO_PUPPET_SESSION=${id} just puppet look`);
      if (!headless) {
        viewer = spawn('python3', [path.join(root, 'scripts/ios-remote/viewer.py'), url], {
          stdio: 'inherit',
        });
        void waitForExit(viewer).then(
          ({ code }) => {
            if (stopping) return;
            viewerCode = code ?? 1;
            stop();
          },
          (error) => {
            console.error(error.message);
            viewerCode = 1;
            stop();
          },
        );
      }
    }
    const result = await exited;
    if (result.error) throw result.error;
    if (stopping && result.code === 143) return viewerCode;
    return result.code ?? 1;
  } finally {
    stop();
    if (exited) await exited;
    rmSync(scratch, { recursive: true, force: true });
    clearTimeout(stopDeadline);
    process.off('SIGINT', interrupt);
    process.off('SIGTERM', interrupt);
  }
}

function validPort(value) {
  return Number.isInteger(value) && value > 0 && value <= 65535;
}
