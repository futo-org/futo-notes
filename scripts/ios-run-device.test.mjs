// apps/ios/run-device.sh against fake tools: which commands each mode runs, in order.
// The signed build itself needs the maintainer's keychain, so only the plumbing is tested here.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

const SCRIPT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../apps/ios/run-device.sh',
);

// The device xcodebuild, exactly as it ran before --build-only existed: the signing flags,
// team and destination must not move.
const XCODEBUILD =
  'xcodebuild -project apps/ios/FutoNotesNative.xcodeproj -scheme FutoNotesNative -configuration Debug ' +
  '-destination generic/platform=iOS -derivedDataPath apps/ios/.build-device DEVELOPMENT_TEAM=TEAM1 ' +
  'CODE_SIGN_STYLE=Automatic CODE_SIGNING_ALLOWED=YES CODE_SIGNING_REQUIRED=YES ' +
  'CODE_SIGN_IDENTITY=Apple Development -allowProvisioningUpdates build';
const APP = 'apps/ios/.build-device/Build/Products/Debug-iphoneos/FutoNotesNative.app';

const PLIST =
  '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>' +
  '<key>CFBundleIdentifier</key><string>com.futo.notes.dev</string></dict></plist>';

describe('apps/ios/run-device.sh', () => {
  let root;
  let log;
  beforeEach(() => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'run-device-'));
    log = path.join(root, 'commands.log');
    fs.mkdirSync(path.join(root, 'apps/ios'), { recursive: true });
    fs.mkdirSync(path.join(root, 'scripts'));
    fs.mkdirSync(path.join(root, 'bin'));
    fs.copyFileSync(SCRIPT, path.join(root, 'apps/ios/run-device.sh'));
    const fake = (body) => `#!/bin/bash\necho "$(basename "$0") $*" >> "$LOG"\n${body}\n`;
    fs.writeFileSync(path.join(root, 'scripts/build-rust-ios.sh'), fake(''));
    const tools = {
      node: 'case "$1" in *ios-device-id.mjs) printf "UDID-${FUTO_IOS_DEVICE:-auto}";; *) printf TEAM1;; esac',
      // An Info.plist, because macOS has the PlistBuddy the script reads the bundle id with.
      xcodebuild: `mkdir -p ${APP} && printf '%s' '${PLIST}' > ${APP}/Info.plist`,
      xcodegen: '',
      xcrun: '',
    };
    for (const [tool, body] of Object.entries(tools))
      fs.writeFileSync(path.join(root, 'bin', tool), fake(body), { mode: 0o755 });
  });
  afterEach(() => fs.rmSync(root, { recursive: true, force: true }));

  const run = (args, env = {}) => {
    const result = spawnSync('bash', [path.join(root, 'apps/ios/run-device.sh'), ...args], {
      encoding: 'utf8',
      env: {
        PATH: `${path.join(root, 'bin')}:${process.env.PATH}`,
        LOG: log,
        ...env,
      },
    });
    const commands = fs.existsSync(log) ? fs.readFileSync(log, 'utf8').trim().split('\n') : [];
    return { ...result, commands };
  };

  it('detects, builds, installs and launches by default, the build command unchanged', () => {
    const { status, stderr, commands } = run([]);
    expect(status, stderr).toBe(0);
    expect(commands).toEqual([
      'node scripts/ios-device-id.mjs',
      'node scripts/ios-signing-team.mjs',
      'build-rust-ios.sh ',
      'xcodegen generate',
      XCODEBUILD,
      `xcrun devicectl device install app --device UDID-auto ${APP}`,
      'xcrun devicectl device process launch --device UDID-auto com.futo.notes.dev',
    ]);
  });

  it('--device names the install target, as FUTO_IOS_DEVICE does', () => {
    const { status, stderr, commands } = run(['--device', 'Justin’s iPad']);
    expect(status, stderr).toBe(0);
    expect(commands.at(-1)).toBe(
      'xcrun devicectl device process launch --device UDID-Justin’s iPad com.futo.notes.dev',
    );
  });

  it('--build-only builds the same signed app and touches no device', () => {
    const { status, stdout, stderr, commands } = run(['--build-only']);
    expect(status, stderr).toBe(0);
    expect(commands).toEqual([
      'node scripts/ios-signing-team.mjs',
      'build-rust-ios.sh ',
      'xcodegen generate',
      XCODEBUILD,
    ]);
    expect(stdout).toContain('not installed');
  });

  it.each([
    [['--device']],
    [['--device', '']],
    [['--bogus']],
    [['--build-only', '--device', 'aha']],
    [['--build-only'], { FUTO_IOS_DEVICE: 'aha' }],
  ])('refuses %j before running anything', (args, env) => {
    const { status, commands } = run(args, env);
    expect(status).toBe(2);
    expect(commands).toEqual([]);
  });
});
