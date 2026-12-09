import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { afterEach, expect, it } from 'vitest';

import { RSYNC_EXCLUDES, buildRsyncArgs, classifyRecipe } from './remote-test.mjs';
import { parseCliArgs } from './remote-test/cli.mjs';
import { LOCKED_FETCH_FN, buildLockScript, buildRunScript } from './remote-test/remote-scripts.mjs';

const scratchpads = [];
afterEach(() => {
  for (const dir of scratchpads.splice(0)) rmSync(dir, { recursive: true, force: true });
});

it('constructs source-only transfer arguments without requiring rsync', () => {
  const args = buildRsyncArgs({
    target: 'justin@fixture',
    remoteDir: '$HOME/ci/futo-main',
    root: '/source checkout',
  });
  expect(args.slice(0, 2)).toEqual(['-az', '--delete']);
  expect(args.slice(-2)).toEqual(['/source checkout/', 'justin@fixture:~/ci/futo-main/']);
  const excludes = args.flatMap((arg, i) => (arg === '--exclude' ? [args[i + 1]] : []));
  expect(excludes).toEqual(
    expect.arrayContaining([
      '/apps/android/build/',
      '/apps/android/**/build/',
      '.gradle',
      '.kotlin',
      '.build-release-compliance',
      'DerivedData',
      '/apps/android/app/src/main/jniLibs/',
      '/apps/ios/*.xcframework/',
    ]),
  );
  for (const sourceRoot of [
    'apps',
    'apps/android',
    'apps/android/app/src',
    'apps/ios/Sources',
    'build.rs',
  ]) {
    expect(excludes).not.toContain(sourceRoot);
    expect(excludes).not.toContain(`/${sourceRoot}/`);
  }
});

// rsync is optional for developers/CI not using the remote runner. The argument
// contract above always runs; this integration verifies real filter semantics.
const rsyncAvailable = !spawnSync('rsync', ['--version']).error;
it.skipIf(!rsyncAvailable)(
  'transfers native sources without generated outputs (optional integration: requires rsync)',
  () => {
    const root = mkdtempSync(path.join(tmpdir(), 'remote-rsync-'));
    scratchpads.push(root);
    const source = path.join(root, 'source');
    const dest = path.join(root, 'dest');
    mkdirSync(dest);
    const sources = [
      'apps/android/app/src/main/App.kt',
      'apps/android/gradle/wrapper/gradle-wrapper.jar',
      'apps/ios/Sources/App.swift',
      'build.rs',
    ];
    const generated = [
      'apps/android/app/build/outputs/app.apk',
      'apps/android/build/cache.bin',
      'apps/android/.gradle/cache.bin',
      'apps/android/.kotlin/cache.bin',
      'apps/android/app/src/main/jniLibs/arm64-v8a/libfuto.so',
      'apps/android/app/src/main/java/uniffi/generated.kt',
      'apps/android/app/src/main/assets/editor.html',
      'apps/ios/.build-release-compliance/cache.bin',
      'apps/ios/DerivedData/cache.bin',
      'apps/ios/FutoNotes.xcframework/lib.a',
      'apps/ios/FutoNotes.xcodeproj/project.pbxproj',
      'apps/ios/Sources/Generated/bindings.swift',
      'apps/ios/Resources/editor.html',
    ];
    for (const file of [...sources, ...generated]) {
      const target = path.join(source, file);
      mkdirSync(path.dirname(target), { recursive: true });
      writeFileSync(target, 'fixture');
    }
    const result = spawnSync(
      'rsync',
      [
        '-a',
        '--dry-run',
        '--out-format=%n',
        ...RSYNC_EXCLUDES.flatMap((pattern) => ['--exclude', pattern]),
        `${source}/`,
        `${dest}/`,
      ],
      { encoding: 'utf8' },
    );
    expect(result.status, result.stderr).toBe(0);
    const transferred = result.stdout.trim().split('\n');
    for (const file of sources) expect(transferred).toContain(file);
    for (const file of generated) expect(transferred).not.toContain(file);
  },
);

it.each([
  'build-ios-capture-fixture',
  'build-ios-capture-fixture-signed',
  'build-ios-native-device',
  'ios-capture-fixture-build-identity',
  'test-ios-capture-artifact',
  'test-ios-capture-fixture',
  'test-ios-editor-stories',
])('refuses the macOS-only recipe %s before any remote work', (recipe) => {
  expect(classifyRecipe(recipe)).toMatchObject({
    allowed: false,
    reason: expect.stringContaining('macOS-only'),
  });
});

it.each([
  ['Host key verification failed.', 'Verify the host fingerprint with Justin'],
  ['Permission denied (publickey).', 'ask Justin to authorize your public key'],
])('explains SSH setup failure: %s', (diagnostic, hint) => {
  const root = mkdtempSync(path.join(tmpdir(), 'remote-ssh-'));
  scratchpads.push(root);
  writeFileSync(
    path.join(root, 'ssh'),
    '#!/bin/sh\nprintf "%s\\n" "$SSH_DIAGNOSTIC" >&2\nexit 255\n',
    { mode: 0o755 },
  );
  const result = spawnSync(
    process.execPath,
    ['scripts/remote-test.mjs', '--host', 'fixture', '--doctor'],
    {
      env: {
        ...process.env,
        PATH: `${root}:${process.env.PATH}`,
        FUTO_REMOTE_USER: 'justin',
        SSH_DIAGNOSTIC: diagnostic,
      },
      encoding: 'utf8',
    },
  );
  expect(result.status).toBe(1);
  expect(result.stderr).toContain(hint);
  expect(result.stderr).toContain('justin@fixture');
});

// Native acceptance needs an explicit ABI set and claimed target across SSH;
// local process environment is not inherited by the remote shell.
it('carries explicit Android build and target settings into the locked recipe only', () => {
  const opts = parseCliArgs([
    '--android-env',
    'ABIS=arm64-v8a,armeabi-v7a,x86_64,x86',
    '--android-env',
    'ANDROID_SERIAL=emulator-5554',
    'test-android-native',
  ]);
  expect(
    parseCliArgs([
      '--android-env',
      'GRADLE_OPTS=-Dorg.gradle.project.android.testInstrumentationRunnerArguments.editorRequire32Bit=true',
      'test-android-native-ui',
    ]).androidEnv.GRADLE_OPTS,
  ).toBe('-Dorg.gradle.project.android.testInstrumentationRunnerArguments.editorRequire32Bit=true');
  expect(opts.androidEnv).toEqual({
    ABIS: 'arm64-v8a,armeabi-v7a,x86_64,x86',
    ANDROID_SERIAL: 'emulator-5554',
  });
  const script = buildRunScript({
    remoteDir: '/owned',
    sourceRepo: 'origin',
    mode: 'git',
    sha: '123',
    nonce: 'owned',
    recipe: opts.recipe,
    androidEnv: opts.androidEnv,
  });
  expect(script).toContain(
    "env 'ABIS=arm64-v8a,armeabi-v7a,x86_64,x86' 'ANDROID_SERIAL=emulator-5554' just 'test-android-native' &",
  );
  for (const value of [
    'HOME=/foreign',
    'ABIS=x86;touch /tmp/injected',
    'ANDROID_SERIAL=../foreign',
    'FUTO_ANDROID_FFI_PROFILE=release',
    'GRADLE_OPTS=-Danything=true',
  ]) {
    expect(() => parseCliArgs(['--android-env', value, 'test-android-native'])).toThrow();
  }
});

// A mistyped --dir must not silently become a fresh worktree with a cold
// install and compile when the caller asked for an existing warm lane.
it('--require-existing refuses a missing remote worktree before creating any state', () => {
  const root = mkdtempSync(path.join(tmpdir(), 'remote-lock-'));
  scratchpads.push(root);
  const runLock = (remoteDir, requireExisting) =>
    spawnSync('bash', ['-s'], {
      input: buildLockScript({ remoteDir, holder: 'test', nonce: 'n', requireExisting }),
      encoding: 'utf8',
    });
  expect(parseCliArgs(['--require-existing', 'check']).requireExisting).toBe(true);
  expect(parseCliArgs(['check']).requireExisting).toBe(false);

  const missing = path.join(root, 'typo', 'lane');
  const refused = runLock(missing, true);
  expect(refused.status).toBe(2);
  expect(refused.stderr).toContain('--require-existing');
  expect(existsSync(path.join(root, 'typo'))).toBe(false);

  const lane = path.join(root, 'lane');
  mkdirSync(lane);
  expect(runLock(lane, true).status).toBe(0);
  expect(existsSync(`${lane}.lock`)).toBe(true);
});

// Remote lanes are worktrees of one repo and share its refs/remotes; parallel
// lanes' fetches failed each other's ref updates until fetches took a flock in
// the common git dir.
const flockAvailable = !spawnSync('flock', ['--version']).error;
it.skipIf(!flockAvailable)(
  'fetches origin under a lock in the shared git dir (optional integration: requires flock)',
  () => {
    const root = mkdtempSync(path.join(tmpdir(), 'remote-fetch-'));
    scratchpads.push(root);
    const git = (...args) => {
      const result = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
      expect(result.status, result.stderr).toBe(0);
      return result.stdout.trim();
    };
    git('init', '-q', '--bare', 'origin.git');
    git('init', '-q', '-b', 'main', 'src');
    git('-C', 'src', 'remote', 'add', 'origin', path.join(root, 'origin.git'));
    git(
      '-C',
      'src',
      '-c',
      'user.name=t',
      '-c',
      'user.email=t@t',
      'commit',
      '-q',
      '--allow-empty',
      '-m',
      'a',
    );
    git('-C', 'src', 'push', '-q', 'origin', 'main');
    git('-C', 'src', 'worktree', 'add', '-q', '--detach', path.join(root, 'lane'));

    const fetch = spawnSync(
      'bash',
      ['-c', `set -e\n${LOCKED_FETCH_FN}\nfetch_origin "$1"`, 'bash', 'lane'],
      {
        cwd: root,
        encoding: 'utf8',
      },
    );
    expect(fetch.status, fetch.stderr).toBe(0);
    expect(git('-C', 'lane', 'rev-parse', 'origin/main')).toBe(
      git('-C', 'src', 'rev-parse', 'main'),
    );
    expect(existsSync(path.join(root, 'src/.git/futo-remote-test-fetch.lock'))).toBe(true);

    const script = buildRunScript({
      remoteDir: '/lane',
      sourceRepo: '/src',
      mode: 'git',
      sha: '123',
      nonce: 'n',
      recipe: 'check',
    });
    expect(script.match(/fetch --quiet origin/g)).toHaveLength(1); // only inside fetch_origin
    expect(script).toContain('fetch_origin "$SOURCE_REPO"');
    expect(script).toContain('fetch_origin .');
  },
);
