// A pooled emulator's adb serial can be recycled by a different AVD. Resolve
// its name and verify the worktree's claim immediately before device access.
// Physical devices require an explicit serial claim; CI non-pool AVDs retain explicit setup.
import { execFileSync } from 'node:child_process';
import { LEGACY_ANDROID_AVDS, readOwner, worktreeRoot, assertPhysicalAndroid } from './pool.mjs';

export function assertAndroidTarget({
  serial = process.env.ANDROID_SERIAL,
  expectedAvd = process.env.ANDROID_AVD_NAME,
  execFile = execFileSync,
  allowPending = false,
} = {}) {
  const options = { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], timeout: 5000 };
  const target = serial || execFile('adb', ['get-serialno'], options).trim();
  if (!target) throw new Error('no Android device selected; run just qa-claim android');
  if (!target.startsWith('emulator-')) return assertPhysicalAndroid(target, { execFile });
  let name;
  try {
    name = execFile('adb', ['-s', target, 'emu', 'avd', 'name'], options).split(/\r?\n/)[0].trim();
  } catch (error) {
    if (error.code !== 'ETIMEDOUT') throw error;
    // The console port can hang while adb shell still works; every later call then times out.
    throw new Error(
      `adb -s ${target} emu avd name timed out: the emulator console is hung ` +
        '(adb shell may still answer); restart that emulator, then re-run just qa-claim android',
      { cause: error },
    );
  }
  if (!name) throw new Error(`cannot identify emulator ${target}; run just qa-claim android`);
  if (expectedAvd && expectedAvd !== name) {
    throw new Error(`${target} is ${name}, expected ${expectedAvd}; re-run just qa-claim android`);
  }
  if (/^futo-qa-\d+$/.test(name) || LEGACY_ANDROID_AVDS.includes(name)) {
    assertAndroidClaim(name, { allowPending });
  }
  return target;
}

// Ownership can be checked while the emulator is offline during a controlled
// restart, when there is no adb transport with which to verify its live name.
export function assertAndroidClaim(name, { allowPending = false } = {}) {
  if (!/^futo-qa-\d+$/.test(name) && !LEGACY_ANDROID_AVDS.includes(name)) {
    throw new Error(`${name} is not a managed QA AVD`);
  }
  const owner = readOwner('android', name);
  if (!owner) throw new Error(`${name} is unclaimed; run just qa-claim android`);
  if (owner.worktree !== worktreeRoot()) {
    throw new Error(
      `${name} is claimed by another worktree (${owner.worktree}); re-run just qa-claim android`,
    );
  }
  if (owner.wipePending && !allowPending)
    throw new Error(`${name} claim is not ready; re-run just qa-claim android`);
}
