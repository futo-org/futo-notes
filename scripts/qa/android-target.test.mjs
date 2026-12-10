import { describe, expect, it } from 'vitest';
import { assertAndroidTarget } from './android-target.mjs';

// pc_97d9769d840a: a hung emulator console made every caller fail with a bare
// "spawnSync adb ETIMEDOUT" that named neither the command nor the fix.
describe('assertAndroidTarget', () => {
  const timeout = () => {
    const error = new Error('spawnSync adb ETIMEDOUT');
    error.code = 'ETIMEDOUT';
    throw error;
  };

  it('names the hung console command and the restart fix when emu avd name times out', () => {
    expect(() => assertAndroidTarget({ serial: 'emulator-5554', execFile: timeout })).toThrow(
      /adb -s emulator-5554 emu avd name timed out: the emulator console is hung.*restart that emulator/,
    );
  });

  it('passes other adb failures through unchanged', () => {
    const failed = () => {
      throw new Error('device offline');
    };
    expect(() => assertAndroidTarget({ serial: 'emulator-5554', execFile: failed })).toThrow(
      'device offline',
    );
  });
});
