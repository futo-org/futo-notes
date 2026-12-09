// qa.mjs Android pool: the futo-qa-N AVDs, their hardware baseline, and booting them.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { assertAndroidTarget } from './android-target.mjs';
import { isAndroidPackageInstallerReady } from './android-package-probe.mjs';
import {
  AVDMANAGER,
  AVD_DIR,
  EMULATOR,
  EMULATOR_LOG_DIR,
  IS_MAC,
  SDKMANAGER,
  die,
  info,
  sleep,
  tryRun,
} from './pool.mjs';

// Baseline for pool AVDs: a cheap-but-current Android phone (Moto G Play,
// Galaxy A16 class) — 720x1600 @320dpi, i.e. 360x800dp at 20:9. 360dp is the
// most common Android width in the wild, so it's the size layout bugs show up
// at first. avdmanager's default when you pass no `-d` is 320x640 @160dpi,
// which is a 2010 handset and too small to QA anything; `-d small_phone` is
// closer but 16:9 and only 640dp tall. The rest of these keys undo the same
// generic default's other 2010-isms (96MB RAM, no GPU, hardware nav keys) —
// without them a 720x1600 API-36 emulator still won't be usable.
const AVD_BASELINE = {
  'hw.lcd.width': '720',
  'hw.lcd.height': '1600',
  'hw.lcd.density': '320',
  'hw.ramSize': '2048',
  'vm.heapSize': '256',
  'hw.gpu.enabled': 'yes',
  'hw.gpu.mode': 'auto',
  'hw.keyboard': 'yes', // type with the host keyboard instead of tapping glass
  'hw.mainKeys': 'no', // software nav, like every phone since ~2016
  'hw.dPad': 'no',
  'hw.trackBall': 'no',
};

// A named device profile (hw.device.name=pixel_6 + its hash) re-asserts that
// device's screen over the keys above — Studio flags the mismatch and offers to
// revert it. Pool AVDs are generic by design, so drop the profile and its skin.
const AVD_PROFILE_KEYS = [
  'hw.device.name',
  'hw.device.manufacturer',
  'hw.device.hash2',
  'skin.name',
  'skin.path',
];

// ── Android emulators ──────────────────────────────────────────────────────

export const avdNames = () => (tryRun(EMULATOR, ['-list-avds']) || '').split('\n').filter(Boolean);

// serial → AVD name for every running emulator (physical devices are skipped). A stalled
// emulator's console never answers, so its name query is bounded and it is left out.
const unanswered = new Set();
export function runningEmus() {
  const out = {};
  const devices = tryRun('adb', ['devices']) || '';
  for (const m of devices.matchAll(/^(emulator-\d+)\tdevice$/gm)) {
    const answer = tryRun('adb', ['-s', m[1], 'emu', 'avd', 'name'], { timeout: 5000 });
    // Said once per run: a caller that skips this emulator would otherwise skip it silently.
    if (answer === null && !unanswered.has(m[1])) {
      unanswered.add(m[1]);
      info(`${m[1]} did not answer its console; treating it as not running`);
    }
    const name = (answer || '').split('\n')[0].trim();
    if (name) out[name] = m[1];
  }
  return out;
}

function installedSystemImage() {
  // A failed listing is not an empty one: without Java, sdkmanager exits with "JAVA_HOME is
  // not set", which used to read as "no Android system image installed".
  const res = spawnSync(SDKMANAGER, ['--list_installed'], {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  if (res.error) die(`cannot run ${SDKMANAGER}: ${res.error.message}`);
  if (res.status !== 0) {
    const output = `${res.stderr}\n${res.stdout}`.trim();
    const java = /java/i.test(output) ? ' (is Java installed and JAVA_HOME set?)' : '';
    die(`sdkmanager --list_installed failed${java}: ${output.split('\n')[0]}`);
  }
  const list = res.stdout;
  const images = [...list.matchAll(/^\s*(system-images;\S+)/gm)].map((m) => m[1]);
  if (!images.length)
    die(
      `no Android system image installed — e.g.: ${SDKMANAGER} "system-images;android-36;google_apis;${IS_MAC ? 'arm64-v8a' : 'x86_64'}"`,
    );
  const arch = process.arch === 'arm64' ? 'arm64-v8a' : 'x86_64';
  // Pick the HIGHEST API level for the host arch. sdkmanager lists images
  // alphabetically, so a plain `.find()` grabs android-30 before android-36 and
  // silently claims a stale emulator — API-35+ behavior (e.g. enforced
  // edge-to-edge) then goes untested. Rank by the numeric API in `android-<N>`;
  // preview/codename images (non-numeric) sort last.
  const apiLevel = (i) => {
    const m = i.match(/;android-(\d+);/);
    return m ? Number(m[1]) : -1;
  };
  const candidates = images
    .filter((i) => i.includes(arch))
    .sort((a, b) => apiLevel(b) - apiLevel(a));
  return candidates[0] || images[0];
}

// Force an AVD's config.ini to AVD_BASELINE. Runs on every claim, not just on
// create, so AVDs made before the baseline existed get fixed in place rather
// than needing a manual recreate. Screen geometry is baked into a saved
// snapshot, so a change means the snapshots have to go and the next boot is
// cold. Deliberately does not touch a running emulator — pulling its snapshots
// out from under it corrupts them; it gets fixed on the next claim after
// shutdown.
export function applyAvdBaseline(name) {
  const dir = path.join(AVD_DIR, `${name}.avd`);
  const cfg = path.join(dir, 'config.ini');
  if (!fs.existsSync(cfg)) return;
  if (runningEmus()[name] || emulatorPid(name)) {
    info(`skipping baseline for ${name}: emulator is running (re-claim after shutdown)`);
    return;
  }

  // config.ini is written as both `k = v` (avdmanager) and `k=v` (Studio).
  // Preserve whichever the file already uses so the diff stays minimal.
  const lines = fs.readFileSync(cfg, 'utf8').split('\n');
  const pending = new Map(Object.entries(AVD_BASELINE));
  let changed = false;
  const out = [];
  for (const line of lines) {
    const m = line.match(/^([\w.]+)(\s*=\s*)(.*)$/);
    if (!m) {
      out.push(line);
      continue;
    }
    if (AVD_PROFILE_KEYS.includes(m[1])) {
      changed = true;
      continue;
    }
    if (!pending.has(m[1])) {
      out.push(line);
      continue;
    }
    const want = pending.get(m[1]);
    pending.delete(m[1]);
    if (m[3].trim() !== want) changed = true;
    out.push(`${m[1]}${m[2]}${want}`);
  }
  if (pending.size) {
    const sep = out.some((l) => /^[\w.]+ = /.test(l)) ? ' = ' : '=';
    for (const [k, v] of pending) out.push(`${k}${sep}${v}`);
    changed = true;
  }
  if (!changed) return;

  info(`applying screen baseline to ${name} (720x1600 @320dpi) — next boot is cold`);
  fs.writeFileSync(cfg, out.filter((l, i) => l !== '' || i < out.length - 1).join('\n'));
  fs.rmSync(path.join(dir, 'snapshots'), { recursive: true, force: true });
  // hardware-qemu.ini is the previous boot's resolved config; stale geometry
  // there wins over config.ini on a fastboot resume.
  fs.rmSync(path.join(dir, 'hardware-qemu.ini'), { force: true });
}

// SettingsProvider acknowledges a put at once but writes settings_secure.xml
// up to 2 s later (SettingsState's MAX_WRITE_SETTINGS_DELAY_MILLIS); even a
// graceful `adb reboot` inside that window boots with the old value.
const SETTINGS_WRITE_DELAY_MS = 3000;

// Android can turn this off after host-keyboard input. Pin it before the app
// runs, then reboot when changed so InputMethodManager observes the setting.
async function pinSoftKeyboard(name, serial) {
  assertAndroidTarget({ serial, expectedAvd: name, allowPending: true });
  const args = ['-s', serial, 'shell', 'settings'];
  const read = () => tryRun('adb', [...args, 'get', 'secure', 'show_ime_with_hard_keyboard']);
  const current = read();
  if (current === null) die(`cannot read the software-keyboard setting on ${name}`);
  if (current.trim() === '1') return false;
  if (
    tryRun('adb', [...args, 'put', 'secure', 'show_ime_with_hard_keyboard', '1']) === null ||
    read()?.trim() !== '1'
  )
    die(`cannot enable the software keyboard on ${name}`);
  await sleep(SETTINGS_WRITE_DELAY_MS);
  return true;
}

// Reboot Android, not its host process: killing the emulator drops whatever
// SettingsProvider has not yet written (see SETTINGS_WRITE_DELAY_MS).
async function rebootGuest(name, serial) {
  const options = { timeout: 5000 };
  const deadline = Date.now() + 180_000;
  assertAndroidTarget({ serial, expectedAvd: name, allowPending: true });
  const before = (
    tryRun('adb', ['-s', serial, 'shell', 'cat', '/proc/sys/kernel/random/boot_id'], options) || ''
  ).trim();
  if (!before) die(`cannot read the Android boot identity on ${name}`);
  assertAndroidTarget({ serial, expectedAvd: name, allowPending: true });
  if (tryRun('adb', ['-s', serial, 'reboot'], options) === null)
    die(`could not reboot Android on ${name}`);
  for (let i = 0; i < 90 && Date.now() < deadline; i++) {
    const after = (
      tryRun('adb', ['-s', serial, 'shell', 'cat', '/proc/sys/kernel/random/boot_id'], options) ||
      ''
    ).trim();
    const booted = (
      tryRun('adb', ['-s', serial, 'shell', 'getprop', 'sys.boot_completed'], options) || ''
    ).trim();
    const packageService =
      tryRun('adb', ['-s', serial, 'shell', 'service', 'check', 'package'], options) || '';
    if (after && after !== before && booted === '1' && packageService.includes('found')) {
      if (isAndroidPackageInstallerReady({ serial, expectedAvd: name, allowPending: true })) {
        assertAndroidTarget({ serial, expectedAvd: name, allowPending: true });
        return;
      }
    }
    await sleep(2000);
  }
  die(`Android on ${name} did not finish rebooting`);
}

// The emulator's window is Qt on X11 only (its SDK ships no Wayland plugin), so a Linux shell
// without DISPLAY, such as an ssh or agent session, boots it headless the way CI does
// (scripts/ci-android-emulator.sh) instead of letting it die opening a window.
const headlessArgs = () =>
  process.platform === 'linux' && !process.env.DISPLAY
    ? ['-no-window', '-no-audio', '-gpu', 'swangle_indirect']
    : [];

// The emulator's own words end a failed boot's message; without them every cause, such as
// a shell that cannot open the emulator's window, read as the same timeout.
function bootFailure(name, log, what) {
  let tail = '';
  try {
    tail = fs.readFileSync(log, 'utf8').trimEnd().split('\n').slice(-15).join('\n');
  } catch {
    // no output to show
  }
  const hint = /Authorization required|could not connect to display|Qt platform plugin/i.test(tail)
    ? "\nThe emulator could not open its window: set DISPLAY and XAUTHORITY to your desktop session's, or unset DISPLAY to boot it without one."
    : '';
  return `emulator ${name} ${what}; its output is in ${log}${tail ? `:\n${tail}` : ''}${hint}`;
}

// A cold boot (every pool boot is one: -no-snapshot-load) took 15-45 s from spawn to a ready
// claim on the Linux workstation (2026-12, three other emulators up, with a window and
// headless alike). Said when a boot starts so a caller sets its timeout to match; the claim
// itself waits up to about seven minutes (the loops below) before it calls a boot dead.
const BOOT_EXPECTED =
  'a cold boot takes 15-45 s on a fast host, up to 3 min on a loaded one or a first boot; this claim waits up to 7 min';

// The pid of a running emulator process (the launcher or its qemu) for AVD `name`, or null.
// The emulator is started detached, so a claim killed mid-boot (a caller's tool timeout)
// leaves it booting, and it shows here before adb lists it as a device.
export function emulatorPid(name, listing = tryRun('ps', ['-A', '-ww', '-o', 'pid=,args=']) || '') {
  for (const line of listing.split('\n')) {
    const m = line.match(/^\s*(\d+)\s+(\S+)\s(.*)$/);
    if (!m || !/(^|\/)(emulator|qemu-system-[\w-]+)$/.test(m[2])) continue;
    const args = m[3].split(/\s+/);
    const at = args.indexOf('-avd');
    if (at >= 0 && args[at + 1] === name) return Number(m[1]);
  }
  return null;
}

// Boot `name`, or wait for the boot a killed claim left running: a second emulator on the
// same AVD is refused ("Running multiple emulators with the same AVD"). Returns its serial.
async function startOrJoinBoot(name, log, emulatorArgs) {
  let failedExit = null;
  const launch = () => {
    info(
      `booting emulator ${name}: ${BOOT_EXPECTED}. It runs detached, so if this claim is killed, re-run it to wait for the same boot`,
    );
    fs.mkdirSync(EMULATOR_LOG_DIR, { recursive: true });
    const output = fs.openSync(log, 'w');
    // Always a cold boot: a quick-boot snapshot saved under another renderer (a headless boot's
    // software GPU, or a hand-started emulator's) loads as a solid black display.
    const args = ['-avd', name, '-no-snapshot-load', ...headlessArgs(), ...emulatorArgs];
    const child = spawn(EMULATOR, args, {
      detached: true,
      stdio: ['ignore', output, output],
    });
    fs.closeSync(output);
    // A clean exit can be a launcher handing off; a failed one is a boot that died.
    child.on('exit', (code, signal) => {
      if (code !== 0) failedExit = signal || `exit code ${code}`;
    });
    child.unref();
  };
  let joined = emulatorPid(name);
  if (joined)
    info(
      `emulator ${name} is already starting (pid ${joined}); waiting for that boot: ${BOOT_EXPECTED}`,
    );
  else launch();
  for (let i = 0; i < 60; i++) {
    await sleep(2000);
    if (failedExit) die(bootFailure(name, log, `exited (${failedExit}) before it booted`));
    const serial = runningEmus()[name];
    if (serial) return serial;
    // The process waited for was shutting down, not starting: boot it now, once.
    if (joined && !emulatorPid(name)) {
      joined = null;
      launch();
    }
  }
  die(bootFailure(name, log, 'did not appear in adb devices'));
}

// Wait until `serial` has booted far enough to install the app, saying how long it has taken.
async function waitForBoot(name, serial, log) {
  const started = Date.now();
  const progress = (i, what) => {
    if (i % 8 === 7) info(`${name}: ${what} (${Math.round((Date.now() - started) / 1000)} s)`);
  };
  for (let i = 0; i < 90; i++) {
    const boot = (
      tryRun('adb', ['-s', serial, 'shell', 'getprop', 'sys.boot_completed']) || ''
    ).trim();
    // boot_completed flips before servicemanager has registered the package
    // service, and the next thing a caller does is install the app —
    // `adb install` then dies with "cmd: Can't find service: package".
    const packageService = tryRun('adb', ['-s', serial, 'shell', 'service', 'check', 'package']);
    if (boot === '1' && (packageService || '').includes('found')) break;
    progress(i, 'still booting');
    await sleep(2000);
    if (i === 89) die(bootFailure(name, log, `(${serial}) did not finish booting`));
  }
  // Probe the install path too: a registered package service can still hit
  // StorageManager.getVolumes() before system_server finishes wiring services.
  for (let i = 0; i < 60; i++) {
    if (isAndroidPackageInstallerReady({ serial, expectedAvd: name, allowPending: true })) return;
    progress(i, 'booted; waiting for its package installer');
    await sleep(2000);
  }
  die(`emulator ${name} (${serial}): storage manager never came up`);
}

export async function ensureAvd(
  name,
  { preserveConfig = false, reboot = false, emulatorArgs = [] } = {},
) {
  if (!avdNames().includes(name)) {
    if (preserveConfig)
      die(`legacy QA AVD ${name} does not exist; create the pinned fixture first`);
    const image = installedSystemImage();
    info(`creating AVD ${name} (${image})`);
    // avdmanager prompts "create a custom hardware profile?" — answer no.
    const res = spawnSync(AVDMANAGER, ['create', 'avd', '-n', name, '-k', image], {
      input: 'no\n',
      encoding: 'utf8',
    });
    if (res.status !== 0) die(`avdmanager create failed:\n${res.stderr || res.stdout}`);
  }
  if (!preserveConfig) applyAvdBaseline(name);
  let serial = runningEmus()[name];
  const wasRunning = Boolean(serial);
  const log = path.join(EMULATOR_LOG_DIR, `${name}.log`);
  if (!serial) serial = await startOrJoinBoot(name, log, emulatorArgs);
  // Also for an emulator adb already lists: a re-run claim can find one mid-boot.
  await waitForBoot(name, serial, log);
  if (wasRunning && reboot) {
    if (!preserveConfig) await pinSoftKeyboard(name, serial);
    await rebootGuest(name, serial);
  }
  if (!preserveConfig && (await pinSoftKeyboard(name, serial))) {
    info(`rebooting Android on ${name} after enabling the software keyboard`);
    await rebootGuest(name, serial);
    // Some images reset it on every boot (a fresh arm64 AVD, a headless swiftshader one), so a
    // second reboot would lose it again: set it for this boot, which the claim is for, and go on.
    if (await pinSoftKeyboard(name, serial))
      info(
        `${name} reset the software-keyboard setting while rebooting; it is set for this boot ` +
          `only, so re-run \`just qa-claim android\` after anything reboots ${name}`,
      );
  }
  return serial;
}

// The debug app every Android QA leg installs. Its vault and sync state outlive
// a claim, so a fresh claim inherited an earlier leg's notes and pushed them to
// its own new server (pc_4bc25890e000). `pm clear` takes the package's storage
// (INTERNAL and APP vaults, prefs, sync state); DEVICE mode keeps its vault in
// shared storage, outside the package (NotesStorage.deviceFolderName(true)).
const DEV_PACKAGE = 'com.futo.notes.dev';
const DEV_DEVICE_VAULT = '/storage/emulated/0/Documents/FUTO Notes Dev';

// Wipe the debug app's data on a pool emulator, leaving the install. Returns an
// error message, or null once the app and the DEVICE-mode vault are both empty.
export function wipeDevApp(serial) {
  const shell = (...args) => tryRun('adb', ['-s', serial, 'shell', ...args]);
  const installed = (shell('pm', 'path', DEV_PACKAGE) || '').includes('package:');
  if (installed && !(shell('pm', 'clear', DEV_PACKAGE) || '').includes('Success')) {
    return `pm clear ${DEV_PACKAGE} failed`;
  }
  // adb shell joins its arguments into one device-side command line.
  shell('rm', '-rf', `"${DEV_DEVICE_VAULT}"`);
  if (shell('ls', `"${DEV_DEVICE_VAULT}"`) !== null) return `could not delete ${DEV_DEVICE_VAULT}`;
  return null;
}
