// This worktree's device claims, as qa.mjs and `just puppet` pick among them.
import fs from 'node:fs';
import { DEV_DIR, readOwner } from './pool.mjs';

// The Android claim this worktree drives: the one its shell exported ($ANDROID_SERIAL by id,
// $ANDROID_AVD_NAME by name), else its first, so a worktree holding a pool emulator and a legacy
// fixture reaches the one it chose. The two naming different claims of this worktree is refused:
// a serial changed in a shell that still exports the other AVD's name would otherwise drive
// whichever claim file sorts first. Mirrors futo-puppet's own_device.
export function ownAndroidDevice(devices) {
  const mine = devices.filter((device) => device.platform === 'android' && !device.extra);
  const { ANDROID_SERIAL: serial, ANDROID_AVD_NAME: avd } = process.env;
  const bySerial = serial ? mine.find((device) => device.id === serial) : undefined;
  const byName = avd ? mine.find((device) => device.name === avd) : undefined;
  if (bySerial && byName && bySerial !== byName) {
    throw new Error(
      `ANDROID_SERIAL=${serial} is ${bySerial.name} and ANDROID_AVD_NAME=${avd} is ` +
        `${byName.id}: this worktree claims both, and the two exports name different ` +
        "devices. Export one claim's pair, as `just qa-claim android` prints it",
    );
  }
  return bySerial ?? byName ?? mine[0] ?? {};
}

export function myDevices(root) {
  const mine = [];
  if (!fs.existsSync(DEV_DIR)) return mine;
  // By name, as `just puppet` reads them (futo-puppet's recorded_device).
  for (const f of fs.readdirSync(DEV_DIR).sort()) {
    const m = f.match(/^(ios|android)-(.+)\.json$/);
    if (!m) continue;
    const owner = readOwner(m[1], m[2]);
    if (owner?.worktree === root) {
      mine.push({
        platform: m[1],
        name: m[2],
        id: owner.id,
        fresh: owner.wipePending === true,
        extra: owner.extra === true,
      });
    }
  }
  return mine;
}
