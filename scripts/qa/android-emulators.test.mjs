import fs from 'node:fs';
import { beforeEach, describe, expect, it, vi } from 'vitest';
const mocks = vi.hoisted(() => ({
  tryRun: vi.fn(),
  spawn: vi.fn(),
  spawnSync: vi.fn(),
  assertTarget: vi.fn(),
  sleep: vi.fn(),
  die: vi.fn((message) => {
    throw new Error(message);
  }),
}));
vi.mock('node:child_process', () => ({
  spawn: mocks.spawn,
  spawnSync: mocks.spawnSync,
  execFileSync: (...args) => {
    const result = mocks.tryRun(...args);
    if (result === null) throw new Error('package service unavailable');
    return result;
  },
}));
vi.mock('./android-target.mjs', () => ({ assertAndroidTarget: mocks.assertTarget }));
vi.mock('./pool.mjs', async () => ({
  AVDMANAGER: 'fake-avdmanager',
  AVD_DIR: '/nonexistent-qa-fixture',
  EMULATOR: 'fake-emulator',
  EMULATOR_LOG_DIR: (await import('../lib/test-temp-dirs.mjs')).tempDir('qa-emulator-logs-'),
  IS_MAC: false,
  SDKMANAGER: 'fake-sdkmanager',
  die: mocks.die,
  info: vi.fn(),
  sleep: mocks.sleep,
  tryRun: mocks.tryRun,
}));
import { emulatorPid, ensureAvd } from './android-emulators.mjs';

describe('pooled emulator soft keyboard baseline', () => {
  let running;
  let showIme;
  let boot;
  let persist;
  let unflushed;
  let processes;
  beforeEach(() => {
    processes = '';
    vi.clearAllMocks();
    mocks.assertTarget.mockImplementation(({ serial }) => serial);
    running = true;
    showIme = '0';
    boot = 0;
    persist = true;
    unflushed = false;
    // SettingsProvider writes an acknowledged put to disk up to 2 s later.
    mocks.sleep.mockImplementation(async (ms) => {
      if (ms > 2000) unflushed = false;
    });
    mocks.spawn.mockImplementation(() => {
      running = true;
      return { unref: vi.fn(), on: vi.fn() };
    });
    mocks.tryRun.mockImplementation((command, args) => {
      const text = args.join(' ');
      if (command === 'fake-emulator' && text === '-list-avds') return 'futo-qa-0\n';
      if (command === 'ps') return processes;
      if (command === 'adb' && text === 'devices') return running ? 'emulator-9998\tdevice\n' : '';
      if (text === '-s emulator-9998 emu avd name') return 'futo-qa-0\nOK\n';
      if (text === '-s emulator-9998 emu kill') {
        // SettingsProvider has acknowledged the put but has not flushed it.
        showIme = '0';
        running = false;
        return 'OK';
      }
      if (text.endsWith('cat /proc/sys/kernel/random/boot_id')) return `boot-${boot}`;
      if (text === '-s emulator-9998 reboot') {
        boot += 1;
        if (!persist || unflushed) showIme = '0';
        unflushed = false;
        return '';
      }
      if (text.includes('settings get secure show_ime_with_hard_keyboard')) return showIme;
      if (text.includes('settings put secure show_ime_with_hard_keyboard 1')) {
        showIme = '1';
        unflushed = true;
        return '';
      }
      if (text.endsWith('getprop sys.boot_completed')) return '1';
      if (text.endsWith('service check package')) return 'Service package: found';
      if (text.endsWith('pm install-create')) return 'Success [17]';
      if (text.endsWith('pm install-abandon 17')) return '';
      throw new Error(`unexpected tool invocation: ${command} ${text}`);
    });
  });

  it('preserves an acknowledged but unflushed setting by rebooting Android gracefully', async () => {
    expect(await ensureAvd('futo-qa-0')).toBe('emulator-9998');
    const commands = mocks.tryRun.mock.calls.map(([, args]) => args.join(' '));
    expect(commands).toContain(
      '-s emulator-9998 shell settings put secure show_ime_with_hard_keyboard 1',
    );
    expect(commands).toContain('-s emulator-9998 reboot');
    expect(commands).not.toContain('-s emulator-9998 emu kill');
    expect(mocks.spawn).not.toHaveBeenCalled();
    expect(showIme).toBe('1');
    expect(mocks.assertTarget).toHaveBeenCalled();
  });

  // The boot wait that covers a listed emulator still mid-boot costs a booted one no wait.
  it('does not reboot an already-correct pooled device', async () => {
    showIme = '1';
    expect(await ensureAvd('futo-qa-0')).toBe('emulator-9998');
    expect(mocks.spawn).not.toHaveBeenCalled();
    expect(mocks.sleep).not.toHaveBeenCalled();
  });

  it('preserves explicitly named legacy fixtures without changing the keyboard baseline', async () => {
    expect(await ensureAvd('futo-qa-0', { preserveConfig: true })).toBe('emulator-9998');
    expect(mocks.tryRun.mock.calls.some(([, args]) => args.includes('settings'))).toBe(false);
    expect(mocks.spawn).not.toHaveBeenCalled();
    expect(mocks.sleep).not.toHaveBeenCalled();
  });
  it('honors an explicit Android reboot even when the keyboard baseline is already correct', async () => {
    showIme = '1';
    expect(await ensureAvd('futo-qa-0', { reboot: true })).toBe('emulator-9998');
    expect(mocks.tryRun).toHaveBeenCalledWith('adb', ['-s', 'emulator-9998', 'reboot'], {
      timeout: 5000,
    });
    expect(mocks.spawn).not.toHaveBeenCalled();
  });

  it('sets it for this boot rather than rebooting forever if it is lost on every boot', async () => {
    persist = false;
    expect(await ensureAvd('futo-qa-0')).toBe('emulator-9998');
    expect(showIme).toBe('1');
    expect(mocks.tryRun.mock.calls.filter(([, args]) => args.at(-1) === 'reboot')).toHaveLength(1);
  });

  it('fails when the setting will not take even for this boot', async () => {
    persist = false;
    let puts = 0;
    const answer = mocks.tryRun.getMockImplementation();
    mocks.tryRun.mockImplementation((command, args) => {
      // The first put holds until the reboot loses it; the one after the reboot does not take.
      if (
        args.join(' ').includes('settings put secure show_ime_with_hard_keyboard 1') &&
        ++puts > 1
      )
        return '';
      return answer(command, args);
    });
    await expect(ensureAvd('futo-qa-0')).rejects.toThrow('cannot enable the software keyboard');
  });

  it('fails before changing a device whose identity check is refused', async () => {
    mocks.assertTarget.mockImplementationOnce(() => {
      throw new Error('wrong owner');
    });
    await expect(ensureAvd('futo-qa-0')).rejects.toThrow('wrong owner');
    expect(
      mocks.tryRun.mock.calls.some(([, args]) => args.includes('put') || args.includes('kill')),
    ).toBe(false);
  });
  it('refuses a recycled emulator before probing its package installer', async () => {
    let ready = false;
    const run = mocks.tryRun.getMockImplementation();
    mocks.tryRun.mockImplementation((command, args, ...options) => {
      const result = run(command, args, ...options);
      if (boot > 0 && args.includes('package')) ready = true;
      return result;
    });
    mocks.assertTarget.mockImplementation(() => {
      if (ready) throw new Error('serial now belongs to another worktree');
    });
    await expect(ensureAvd('futo-qa-0')).rejects.toThrow('another worktree');
    const calls = mocks.tryRun.mock.calls.map(([, args]) => args.join(' '));
    const rebooted = calls.indexOf('-s emulator-9998 reboot');
    expect(rebooted).toBeGreaterThan(0);
    expect(calls.slice(rebooted).some((call) => call.includes('install-create'))).toBe(false);
  });
  it('also refuses a recycled serial during first-boot package readiness', async () => {
    running = false;
    mocks.assertTarget.mockImplementation(() => {
      throw new Error('wrong first-boot owner');
    });
    await expect(ensureAvd('futo-qa-0')).rejects.toThrow('wrong first-boot owner');
    expect(mocks.tryRun.mock.calls.some(([, args]) => args.includes('install-create'))).toBe(false);
  });

  it('retries a package service failure but never ignores session cleanup failure', async () => {
    running = false;
    const run = mocks.tryRun.getMockImplementation();
    let attempts = 0;
    mocks.tryRun.mockImplementation((command, args, ...options) => {
      if (args.includes('install-create') && attempts++ === 0) return null;
      if (args.includes('install-abandon')) return null;
      return run(command, args, ...options);
    });
    await expect(ensureAvd('futo-qa-0')).rejects.toThrow('package service unavailable');
    expect(attempts).toBe(2);
    expect(mocks.tryRun.mock.calls.some(([, args]) => args.includes('install-abandon'))).toBe(true);
  });

  it('fails fast with the emulator output when a first boot dies', async () => {
    running = false;
    mocks.spawn.mockImplementation((command, args, { stdio }) => {
      fs.writeSync(stdio[2], 'Authorization required, but no authorization protocol specified\n');
      return { unref: vi.fn(), on: (event, listener) => listener(1, null) };
    });
    const failure = ensureAvd('futo-qa-0').catch((error) => error.message);
    await expect(failure).resolves.toMatch(/exited \(exit code 1\) before it booted/);
    await expect(failure).resolves.toMatch(/futo-qa-0\.log:\nAuthorization required/);
    await expect(failure).resolves.toContain('set DISPLAY and XAUTHORITY');
    expect(mocks.assertTarget).not.toHaveBeenCalled();
  });

  it('says sdkmanager needs Java instead of reporting no system image', async () => {
    mocks.spawnSync.mockReturnValue({
      status: 1,
      stdout: '',
      stderr: "ERROR: JAVA_HOME is not set and no 'java' command could be found in your PATH.\n",
    });
    const failure = ensureAvd('futo-qa-1');
    await expect(failure).rejects.toThrow(
      /is Java installed and JAVA_HOME set\?.*JAVA_HOME is not set/,
    );
    expect(mocks.spawnSync).toHaveBeenCalledWith(
      'fake-sdkmanager',
      ['--list_installed'],
      expect.any(Object),
    );
    expect(mocks.spawn).not.toHaveBeenCalled();
  });

  it.runIf(process.platform === 'linux').each([
    ['', true],
    [':0', false],
  ])('with DISPLAY=%j boots headless: %s', async (display, headless) => {
    vi.stubEnv('DISPLAY', display);
    running = false;
    try {
      await ensureAvd('futo-qa-0');
    } finally {
      vi.unstubAllEnvs();
    }
    const [, args] = mocks.spawn.mock.calls[0];
    expect(args.includes('-no-window')).toBe(headless);
    expect(args.slice(0, 3)).toEqual(['-avd', 'futo-qa-0', '-no-snapshot-load']);
  });

  it.each([false, true])('bounds package readiness during boot (reboot=%s)', async (reboot) => {
    running = reboot;
    // The shared boundary must permit a pending claim without losing target identity.
    await expect(ensureAvd('futo-qa-0', { reboot })).resolves.toBe('emulator-9998');
    expect(mocks.assertTarget).toHaveBeenCalledWith(
      expect.objectContaining({
        serial: 'emulator-9998',
        expectedAvd: 'futo-qa-0',
        allowPending: true,
        execFile: expect.any(Function),
      }),
    );
    const probes = mocks.tryRun.mock.calls.filter(([, args]) => args.includes('pm'));
    expect(probes.length).toBeGreaterThan(0);
    expect(
      probes.every(([, , options]) => options.timeout === 5000 && options.killSignal === 'SIGKILL'),
    ).toBe(true);
  });

  it.each([false, true])(
    'waits for a running emulator to finish booting rather than reading it mid-boot (reboot=%s)',
    async (reboot) => {
      showIme = '1';
      let polls = 0;
      const answer = mocks.tryRun.getMockImplementation();
      mocks.tryRun.mockImplementation((command, args, ...options) => {
        if (args.join(' ').endsWith('getprop sys.boot_completed')) return ++polls < 3 ? '' : '1';
        // A device mid-boot has no settings provider yet.
        if (polls < 3 && args.includes('settings')) return null;
        return answer(command, args, ...options);
      });
      await expect(ensureAvd('futo-qa-0', { reboot })).resolves.toBe('emulator-9998');
      expect(polls).toBeGreaterThanOrEqual(3);
      expect(mocks.spawn).not.toHaveBeenCalled();
    },
  );

  it('joins the boot a killed claim left running instead of starting a second emulator', async () => {
    showIme = '1';
    running = false;
    processes =
      '  4242 /sdk/emulator/qemu/linux-x86_64/qemu-system-x86_64 -avd futo-qa-0 -no-snapshot-load\n';
    let waits = 0;
    mocks.sleep.mockImplementation(async () => {
      if (++waits === 2) running = true;
    });
    await expect(ensureAvd('futo-qa-0')).resolves.toBe('emulator-9998');
    expect(mocks.spawn).not.toHaveBeenCalled();
  });

  it('boots after all when the emulator it waited for was shutting down', async () => {
    showIme = '1';
    running = false;
    processes = '  4242 /sdk/emulator/emulator -avd futo-qa-0\n';
    mocks.sleep.mockImplementation(async () => {
      processes = '';
    });
    await expect(ensureAvd('futo-qa-0')).resolves.toBe('emulator-9998');
    expect(mocks.spawn).toHaveBeenCalledTimes(1);
  });
});

describe('emulatorPid', () => {
  const listing = [
    '  101 /usr/bin/node scripts/qa.mjs claim android --avd futo-qa-1',
    '  202 /sdk/emulator/qemu/linux-x86_64/qemu-system-x86_64 -avd futo-qa-10 -no-window',
    '  303 /sdk/emulator/qemu/darwin-aarch64/qemu-system-aarch64 -avd futo-qa-1 -no-snapshot-load',
  ].join('\n');
  it('finds the emulator process for exactly that AVD, never a command naming it', () => {
    expect(emulatorPid('futo-qa-1', listing)).toBe(303);
    expect(emulatorPid('futo-qa-10', listing)).toBe(202);
    expect(emulatorPid('futo-qa-2', listing)).toBeNull();
  });
});
