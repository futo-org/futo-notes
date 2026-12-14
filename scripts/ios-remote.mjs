#!/usr/bin/env node
// Run native iOS checks from Linux with an immutable source snapshot in a
// dedicated Mac worktree. The native OS lock spans source application, builds,
// tests and diagnostic collection. Public recipes remain the selector owner.
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir, userInfo } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { shQuote } from './remote-test/remote-env.mjs';
import { checkViewer, runPreview } from './ios-remote/preview.mjs';
import { snapshotSource } from './ios-remote/snapshot.mjs';
import {
  bootstrapScript,
  cleanupScript,
  preflightScript,
  runScript,
} from './ios-remote/scripts.mjs';

const ROOT = path.resolve(fileURLToPath(new URL('../', import.meta.url)));
const ALLOWED = new Set([
  'test-ios-native',
  'test-ios-native-ui',
  'test-ios-native-full',
  'test-ios-stories',
  'build-ios-native',
  'build-rust-ios',
  'lint-swift',
]);
const HELP = `just ios-remote [--host H] [--user U] [--repo PATH] <recipe> [suite/class...]
Runs current tracked and untracked source on macOS; ignored build/cache files stay local.
Recipes: ${[...ALLOWED].join(', ')}.
Defaults: FUTO_IOS_REMOTE_HOST or justins-macbook-pro; FUTO_IOS_REMOTE_USER or local user;
FUTO_IOS_REMOTE_REPO or $HOME/Developer/futo-notes/futo-notes.
Repository paths must be absolute or start with $HOME/ or ~/.
Mac prerequisites: noninteractive SSH, Xcode/runtime, xcodegen, Python 3, Git, pnpm and pinned Node.
Tests claim a pooled simulator for the dedicated worktree and release it after real process exit.
`;

const PREVIEW_HELP = `just ios-preview [--host H] [--user U] [--repo PATH] [--headless]
Build and open a preview of this checkout on a claimed Mac simulator.
Set --host or FUTO_IOS_REMOTE_HOST to your Mac's SSH hostname.
Use --headless to print the stream URL and Puppet command without opening a window.
Stop with Ctrl+C or close the simulator window.
`;

export function parseIosRemoteArgs(args, env = process.env, preview = false) {
  const options = {
    host: env.FUTO_IOS_REMOTE_HOST || (preview ? '' : 'justins-macbook-pro'),
    user: env.FUTO_IOS_REMOTE_USER || userInfo().username,
    repo: env.FUTO_IOS_REMOTE_REPO || '$HOME/Developer/futo-notes/futo-notes',
  };
  let index = 0;
  for (; index < args.length && args[index].startsWith('-'); index++) {
    const flag = args[index];
    if (flag === '--help' || flag === '-h') return { help: true };
    if (preview && flag === '--headless') {
      options.headless = true;
      continue;
    }
    if (
      !['--host', '--user', '--repo'].includes(flag) ||
      !args[index + 1] ||
      args[index + 1].startsWith('-')
    )
      throw new Error(`Invalid option: ${flag}`);
    options[flag.slice(2)] = args[++index];
  }
  if (preview && !options.host)
    throw new Error('Set FUTO_IOS_REMOTE_HOST or pass --host for your Mac');
  if (preview && index !== args.length) throw new Error(PREVIEW_HELP);
  options.recipe = preview ? 'ios-preview' : args[index];
  options.recipeArgs = args.slice(index + 1);
  if (!preview && !ALLOWED.has(options.recipe))
    throw new Error(`Choose a native iOS recipe. ${HELP}`);
  if (
    !/^[a-zA-Z0-9][a-zA-Z0-9.:-]*$/.test(options.host) ||
    !/^[a-zA-Z_][a-zA-Z0-9_-]*$/.test(options.user)
  )
    throw new Error('Invalid SSH host or user');
  return options;
}

function checked(command, args, options) {
  const result = spawnSync(command, args, options);
  if (result.error) throw result.error;
  if (result.status !== 0) {
    const error = new Error(`${command} failed (exit ${result.status ?? result.signal})`);
    error.exitCode = result.status ?? 1;
    throw error;
  }
  return result;
}

export async function main(args = process.argv.slice(2)) {
  let scratch;
  let remote;
  let sshArgs;
  let runStarted = false;
  const preview = args[0] === '--preview';
  try {
    const options = parseIosRemoteArgs(preview ? args.slice(1) : args, process.env, preview);
    if (options.help) {
      console.log(preview ? PREVIEW_HELP : HELP);
      return 0;
    }
    if (preview && !options.headless) checkViewer();
    const pin = readFileSync(path.join(ROOT, '.nvmrc'), 'utf8').trim().replace(/^v/, '');
    sshArgs = [
      '-T',
      '-o',
      'BatchMode=yes',
      '-o',
      'ConnectTimeout=8',
      '-o',
      'ServerAliveInterval=15',
      '-o',
      'ServerAliveCountMax=3',
      `${options.user}@${options.host}`,
    ];
    scratch = mkdtempSync(path.join(tmpdir(), 'futo-ios-remote-'));
    const source = snapshotSource(ROOT, scratch);
    for (const [sourceFile, targetFile] of [
      ['scripts/ios-test-session.py', 'session.py'],
      ['scripts/ios-remote/apply-snapshot.py', 'apply.py'],
      ['scripts/ios-build-space.mjs', 'space.mjs'],
    ]) {
      writeFileSync(
        path.join(scratch, targetFile),
        execFileSync('tar', ['-xOf', path.join(scratch, 'source.tar.gz'), sourceFile]),
      );
    }
    const preflight = checked('ssh', [...sshArgs, 'bash -s'], {
      input: preflightScript({
        ...options,
        pin,
        id: source.id,
        spaceSource: readFileSync(path.join(scratch, 'space.mjs'), 'utf8'),
        minFreeGiB: process.env.FUTO_IOS_MIN_FREE_GIB || '2',
      }),
      encoding: 'utf8',
      stdio: ['pipe', 'pipe', 'inherit'],
    });
    remote = JSON.parse(preflight.stdout);
    writeFileSync(path.join(scratch, 'run.sh'), runScript(source));
    const files = [
      'source.tar.gz',
      'manifest.json',
      'session.py',
      'apply.py',
      'space.mjs',
      'run.sh',
      ...(source.bundle ? ['source.bundle'] : []),
    ];
    // OpenSSH scp uses SFTP: filenames are argv values, not a remote shell program.
    checked(
      'scp',
      [
        '-B',
        '-o',
        'ConnectTimeout=8',
        ...files.map((file) => path.join(scratch, file)),
        `${options.user}@${options.host}:${remote.runDir}/`,
      ],
      { stdio: 'inherit' },
    );
    console.log(
      `[ios-remote] host=${options.host} sha=${source.sha} snapshot=${source.digest} worktree=${remote.remoteDir} recipe=${options.recipe}`,
    );
    const recipe = [options.recipe, ...options.recipeArgs].map(shQuote).join(' ');
    const bootstrap = bootstrapScript({
      ...options,
      ...source,
      ...remote,
      pin,
      minFreeGiB: process.env.FUTO_IOS_MIN_FREE_GIB || '2',
      forwarded: Object.fromEntries(
        [
          'FUTO_IOS_FFI_PROFILE',
          'FUTO_IOS_TEST_DIAGNOSTICS',
          'IOS_STORY_FILTER',
          'IOS_TEXT_INPUT',
          'IOS_STORY_NO_RESTART',
        ]
          .filter((key) => process.env[key] !== undefined)
          .map((key) => [key, process.env[key]]),
      ),
    });
    if (preview)
      return await runPreview({
        root: ROOT,
        sshArgs,
        remote,
        pin,
        headless: options.headless,
        onStarted: () => {
          runStarted = true;
        },
        command: `bash -c ${shQuote(bootstrap)} bash ${recipe}`,
      });
    runStarted = true;
    const result = spawnSync('ssh', [...sshArgs, `bash -s -- ${recipe}`], {
      input: bootstrap,
      stdio: ['pipe', 'inherit', 'inherit'],
    });
    const code = result.status ?? 1;
    console.log(
      `[ios-remote] ${code === 0 ? 'PASS' : code === 75 ? 'BUSY' : 'FAIL'} — ${options.recipe}, exit ${code}, snapshot=${source.digest}`,
    );
    return code;
  } catch (error) {
    console.error(`${preview ? 'ios-preview' : 'ios-remote'}: ${error.message}`);
    return error.exitCode ?? 2;
  } finally {
    if (remote && !runStarted) {
      spawnSync('ssh', [...sshArgs, 'bash -s'], {
        input: cleanupScript(remote.runDir),
        stdio: ['pipe', 'ignore', 'inherit'],
        timeout: 15000,
      });
    }
    if (scratch) rmSync(scratch, { recursive: true, force: true });
  }
}
if (import.meta.main) process.exitCode = await main();
