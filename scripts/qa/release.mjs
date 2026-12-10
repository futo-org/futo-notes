// Releasing this worktree's claims and reaping deleted worktrees' devices and servers:
// `qa.mjs release` and `qa.mjs gc`, and the device shutdown both share.
import fs from 'node:fs';
import path from 'node:path';
import { runningEmus } from './android-emulators.mjs';
import { findSim } from './ios-simulators.mjs';
import { myDevices } from './my-devices.mjs';
import {
  AVDMANAGER,
  DEV_DIR,
  IS_MAC,
  LEGACY_ANDROID_AVDS,
  SRV_DIR,
  die,
  info,
  ownerIsStale,
  ownerPath,
  readOwner,
  tryRun,
  worktreeRoot,
} from './pool.mjs';
import { readJson, serverStop, stopServerDir } from './slot-server.mjs';

function shutdownDevice(platform, name) {
  if (platform === 'android' && name.startsWith('physical-')) return;
  if (platform === 'ios') {
    const sim = IS_MAC && findSim(name);
    if (sim && sim.state === 'Booted') tryRun('xcrun', ['simctl', 'shutdown', sim.udid]);
  } else {
    const serial = runningEmus()[name];
    if (serial && tryRun('adb', ['-s', serial, 'emu', 'kill'], { timeout: 5000 }) === null)
      info(`could not stop emulator ${name} (${serial}): its console did not answer`);
  }
}

// A named platform releases only that platform's claims: two agents QA-ing iOS
// and Android from one worktree must not tear down each other's device. It also
// leaves the sync server up, because a sibling leg may use it without holding
// any device (desktop claims none). A bare release is the last one out and
// stops the server too.
export function cmdRelease(flags) {
  const unknownFlag = flags.find((arg) => arg.startsWith('--') && arg !== '--shutdown');
  if (unknownFlag) die(`unknown release option ${unknownFlag}`);
  const positional = flags.filter((arg) => !arg.startsWith('--'));
  if (positional.length > 1) die('release accepts at most one platform: ios or android');
  const platform = positional[0];
  if (platform && platform !== 'ios' && platform !== 'android') {
    die(`unknown release platform ${platform}; use ios or android`);
  }
  const shutdown = flags.includes('--shutdown');
  const root = worktreeRoot();
  for (const { platform: claimedPlatform, name } of myDevices(root).filter(
    (device) => !platform || device.platform === platform,
  )) {
    if (shutdown) shutdownDevice(claimedPlatform, name);
    fs.rmSync(ownerPath(claimedPlatform, name), { force: true });
    info(`released ${claimedPlatform} ${name}`);
  }
  if (!platform) serverStop(root, false);
}

export function cmdGc() {
  if (fs.existsSync(DEV_DIR)) {
    for (const f of fs.readdirSync(DEV_DIR)) {
      const m = f.match(/^(ios|android)-(.+)\.json$/);
      if (!m) continue;
      const owner = readOwner(m[1], m[2]);
      if (m[1] === 'android' && m[2].startsWith('physical-')) continue;
      if (!owner || !ownerIsStale(owner)) continue;
      info(`gc: ${m[1]} ${m[2]} owned by deleted worktree ${owner.worktree}`);
      // Legacy fixture images belong to the developer: gc only releases the claim.
      if (m[1] === 'android' && LEGACY_ANDROID_AVDS.includes(m[2])) {
        fs.rmSync(ownerPath(m[1], m[2]), { force: true });
        continue;
      }
      shutdownDevice(m[1], m[2]);
      if (m[1] === 'ios' && IS_MAC) {
        const sim = findSim(m[2]);
        if (sim) tryRun('xcrun', ['simctl', 'delete', sim.udid]);
      } else if (m[1] === 'android') {
        tryRun(AVDMANAGER, ['delete', 'avd', '-n', m[2]]);
      }
      fs.rmSync(ownerPath(m[1], m[2]), { force: true });
    }
  }
  if (fs.existsSync(SRV_DIR)) {
    for (const d of fs.readdirSync(SRV_DIR)) {
      const meta = readJson(path.join(SRV_DIR, d, 'meta.json'));
      if (meta && !fs.existsSync(meta.worktree)) {
        info(`gc: server ${d} for deleted worktree ${meta.worktree}`);
        stopServerDir(path.join(SRV_DIR, d), meta, true);
      }
    }
  }
  info('gc done');
}
