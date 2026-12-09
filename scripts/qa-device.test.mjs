import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { slotOf } from './lib/slot.mjs';
import { BOOTED_EMULATOR_ADB_CASES } from './qa/android-boot-test-data.mjs';

const QA = path.join(path.dirname(fileURLToPath(import.meta.url)), 'qa.mjs');

// Runs qa.mjs for real against a throwaway HOME and git repo, as qa.test.mjs does; each case
// spawns it, so the file timeout covers loaded CI runners the same way.
vi.setConfig({ testTimeout: 30_000 });

// `just puppet` claims through `device` on a worktree's first phone command, so it must never
// take a pool device another live worktree owns. With the whole pool owned by one, it refuses
// before touching adb or the emulator, and every owner file is left as it was.
describe('qa.mjs device', () => {
  let home;
  let root;
  let other;

  const ownerFile = (index) =>
    path.join(home, '.futo-notes-qa', 'devices', `android-futo-qa-${index}.json`);

  beforeEach(() => {
    home = fs.mkdtempSync(path.join(os.tmpdir(), 'qa-home-'));
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'qa-wt-')));
    other = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'qa-other-')));
    execFileSync('git', ['init', '-q', root]);
    fs.mkdirSync(path.dirname(ownerFile(0)), { recursive: true });
    for (let index = 0; index < 7; index++) {
      fs.writeFileSync(ownerFile(index), JSON.stringify({ worktree: other }));
    }
  });

  afterEach(() => {
    for (const dir of [home, root, other]) fs.rmSync(dir, { recursive: true, force: true });
  });

  it('never takes a device another live worktree owns', () => {
    const result = spawnSync(process.execPath, [QA, 'device', 'android'], {
      cwd: root,
      env: { ...process.env, HOME: home },
      encoding: 'utf8',
    });
    expect(result.status).not.toBe(0);
    expect(result.stderr).toContain('owned by live worktrees');
    expect(result.stdout).toBe('');
    for (let index = 0; index < 7; index++) {
      expect(JSON.parse(fs.readFileSync(ownerFile(index), 'utf8')).worktree).toBe(other);
    }
  });

  // A free slot is claimed by name and handed over wiped, as `claim` does. A stub adb and
  // emulator stand in for one running pool emulator; calls.log records what reached adb.
  it('claims a free device and wipes the debug app before handing it out', () => {
    const name = `futo-qa-${slotOf(root) % 7}`;
    fs.rmSync(ownerFile(slotOf(root) % 7));
    const bin = path.join(home, 'bin');
    const calls = path.join(home, 'calls.log');
    fs.mkdirSync(path.join(home, 'sdk', 'emulator'), { recursive: true });
    fs.mkdirSync(bin);
    const stub = (file, body) =>
      fs.writeFileSync(file, `#!/bin/sh\necho "$*" >> ${calls}\n${body}\n`, { mode: 0o755 });
    stub(path.join(home, 'sdk', 'emulator', 'emulator'), `echo ${name}`);
    stub(
      path.join(bin, 'adb'),
      [
        'case "$*" in',
        '  devices) printf "List of devices attached\\nemulator-5554\\tdevice\\n" ;;',
        `  *"emu avd name") printf "${name}\\nOK\\n" ;;`,
        BOOTED_EMULATOR_ADB_CASES,
        '  *"settings get secure show_ime_with_hard_keyboard") echo 1 ;;',
        '  *" shell ls "*|*" shell pm path "*) exit 1 ;;',
        'esac',
      ].join('\n'),
    );
    const result = spawnSync(process.execPath, [QA, 'device', 'android'], {
      cwd: root,
      env: {
        ...process.env,
        HOME: home,
        ANDROID_HOME: path.join(home, 'sdk'),
        ANDROID_AVD_HOME: path.join(home, 'avd'),
        PATH: `${bin}${path.delimiter}${process.env.PATH}`,
      },
      encoding: 'utf8',
    });
    expect(result.status, result.stderr).toBe(0);
    expect(JSON.parse(result.stdout)).toEqual({ name, id: 'emulator-5554' });
    const owner = JSON.parse(fs.readFileSync(ownerFile(slotOf(root) % 7), 'utf8'));
    expect(owner).toMatchObject({ worktree: root, id: 'emulator-5554' });
    expect(owner.wipePending).toBeUndefined();
    expect(fs.readFileSync(calls, 'utf8')).toContain('shell rm -rf');
  });

  // pc_5a7b1939dc6b: a worktree holding a legacy fixture and a pool emulator drove the legacy
  // one (first by file name) whatever its shell exported.
  it("picks the claim the shell exported among this worktree's own", () => {
    const legacy = path.join(home, '.futo-notes-qa', 'devices', 'android-futo-api30.json');
    fs.writeFileSync(legacy, JSON.stringify({ worktree: root, id: 'emulator-5562' }));
    fs.writeFileSync(ownerFile(6), JSON.stringify({ worktree: root, id: 'emulator-5556' }));
    const bin = path.join(home, 'bin');
    fs.mkdirSync(bin);
    fs.writeFileSync(
      path.join(bin, 'adb'),
      [
        '#!/bin/sh',
        'case "$*" in',
        '  devices) printf "List of devices attached\\nemulator-5556\\tdevice\\nemulator-5562\\tdevice\\n" ;;',
        '  "-s emulator-5556 emu avd name") printf "futo-qa-6\\nOK\\n" ;;',
        '  "-s emulator-5562 emu avd name") printf "futo-api30\\nOK\\n" ;;',
        '  *) exit 1 ;;',
        'esac',
      ].join('\n'),
      { mode: 0o755 },
    );
    const run = (extra) =>
      spawnSync(process.execPath, [QA, 'device', 'android'], {
        cwd: root,
        env: {
          ...process.env,
          ANDROID_SERIAL: '',
          ANDROID_AVD_NAME: '',
          ...extra,
          HOME: home,
          PATH: `${bin}${path.delimiter}${process.env.PATH}`,
        },
        encoding: 'utf8',
      });
    const device = (extra) => {
      const result = run(extra);
      expect(result.status, result.stderr).toBe(0);
      return JSON.parse(result.stdout);
    };
    expect(device({})).toEqual({ name: 'futo-api30', id: 'emulator-5562' });
    expect(device({ ANDROID_SERIAL: 'emulator-5556' })).toEqual({
      name: 'futo-qa-6',
      id: 'emulator-5556',
    });
    expect(device({ ANDROID_AVD_NAME: 'futo-qa-6' })).toEqual({
      name: 'futo-qa-6',
      id: 'emulator-5556',
    });
    // Another worktree's device is never chosen, whatever the shell says.
    expect(device({ ANDROID_SERIAL: 'emulator-5554' })).toEqual({
      name: 'futo-api30',
      id: 'emulator-5562',
    });
    // A serial changed in a shell that still exports the other claim's AVD name names two of
    // this worktree's devices: refused, not settled by which claim file sorts first.
    const both = run({ ANDROID_SERIAL: 'emulator-5556', ANDROID_AVD_NAME: 'futo-api30' });
    expect(both.status).not.toBe(0);
    expect(both.stdout).toBe('');
    expect(both.stderr).toMatch(
      /ANDROID_SERIAL=emulator-5556 is futo-qa-6.*ANDROID_AVD_NAME=futo-api30 is emulator-5562/,
    );
  });
});
