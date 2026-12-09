import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { afterEach, describe, expect, it } from 'vitest';

const root = path.resolve(import.meta.dirname, '..');
const scratch = [];
afterEach(() => {
  for (const dir of scratch.splice(0)) fs.rmSync(dir, { recursive: true, force: true });
});

const ALL_IOS_TARGETS = 'aarch64-apple-ios\naarch64-apple-ios-sim\nx86_64-apple-ios\n';
function writeRustup(bin, installed = ALL_IOS_TARGETS) {
  fs.writeFileSync(path.join(bin, 'rustup'), `#!/bin/sh\nprintf '${installed}'\n`, {
    mode: 0o755,
  });
}

describe('iOS build host preflight', () => {
  it('refuses a non-macOS host before invoking Cargo', () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ios-build-host-'));
    scratch.push(dir);
    const cargoMarker = path.join(dir, 'cargo-was-run');
    const uname = path.join(dir, 'uname');
    const cargo = path.join(dir, 'cargo');
    fs.writeFileSync(uname, '#!/bin/sh\nprintf Linux\n', { mode: 0o755 });
    fs.writeFileSync(cargo, `#!/bin/sh\nprintf called > '${cargoMarker}'\n`, { mode: 0o755 });

    const result = spawnSync('bash', ['scripts/build-rust-ios.sh'], {
      cwd: root,
      encoding: 'utf8',
      env: { ...process.env, PATH: `${dir}${path.delimiter}${process.env.PATH}` },
    });

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('iOS builds require macOS');
    expect(fs.existsSync(cargoMarker)).toBe(false);
  });

  it('rejects inadequate target-volume space before invoking Cargo', () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ios-build-storage-'));
    scratch.push(dir);
    fs.mkdirSync(path.join(dir, 'scripts'));
    for (const file of ['build-rust-ios.sh', 'ios-build-space.mjs']) {
      fs.copyFileSync(path.join(root, 'scripts', file), path.join(dir, 'scripts', file));
    }
    const bin = path.join(dir, 'bin');
    fs.mkdirSync(bin);
    const marker = path.join(dir, 'cargo-was-run');
    fs.writeFileSync(path.join(bin, 'uname'), '#!/bin/sh\nprintf Darwin\n', { mode: 0o755 });
    writeRustup(bin);
    fs.writeFileSync(path.join(bin, 'cargo'), `#!/bin/sh\nprintf called > '${marker}'\n`, {
      mode: 0o755,
    });
    const result = spawnSync('bash', ['scripts/build-rust-ios.sh'], {
      cwd: dir,
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: `${bin}${path.delimiter}${process.env.PATH}`,
        CARGO_TARGET_DIR: path.join(dir, 'future-target'),
        FUTO_IOS_MIN_FREE_GIB: '999999',
      },
    });
    expect(result.status, result.stderr).toBe(1);
    expect(result.stderr).toContain('iOS build storage');
    expect(result.stderr).toContain('just wt gc --sizes');
    expect(fs.existsSync(marker)).toBe(false);
  });

  it.each([
    ['', 'aarch64-apple-ios x86_64-apple-ios'],
    ['1', null],
  ])('names every missing Rust iOS target in one command (sim-only %j)', (simOnly, missing) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ios-build-targets-'));
    scratch.push(dir);
    const marker = path.join(dir, 'cargo-was-run');
    fs.writeFileSync(path.join(dir, 'uname'), '#!/bin/sh\nprintf Darwin\n', { mode: 0o755 });
    writeRustup(dir, 'aarch64-apple-ios-sim\nx86_64-unknown-linux-gnu\n');
    fs.writeFileSync(path.join(dir, 'cargo'), `#!/bin/sh\nprintf called > '${marker}'\n`, {
      mode: 0o755,
    });
    const result = spawnSync('bash', ['scripts/build-rust-ios.sh'], {
      cwd: root,
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: `${dir}${path.delimiter}${process.env.PATH}`,
        FUTO_IOS_SIM_ARM64_ONLY: simOnly,
        CARGO_TARGET_DIR: path.join(dir, 'target'),
        FUTO_IOS_MIN_FREE_GIB: '999999',
      },
    });
    expect(result.status, result.stderr).toBe(1);
    if (missing) {
      expect(result.stderr).toContain(`rustup target add ${missing}\n`);
    } else {
      // The arm64-simulator-only build needs no other target, so it reaches
      // the next preflight (storage) instead.
      expect(result.stderr).not.toContain('rustup target add');
      expect(result.stderr).toContain('iOS build storage');
    }
    expect(fs.existsSync(marker)).toBe(false);
  });
});

it.each(['', '/sdk/inherited-macos'])(
  'selects the matching SDK for every Rust build (inherited %j)',
  (sdkroot) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ios-build-sdk-'));
    scratch.push(dir);
    fs.mkdirSync(path.join(dir, 'scripts'));
    for (const file of ['build-rust-ios.sh', 'ios-build-space.mjs']) {
      fs.copyFileSync(path.join(root, 'scripts', file), path.join(dir, 'scripts', file));
    }
    const bin = path.join(dir, 'bin');
    fs.mkdirSync(bin);
    const trace = path.join(dir, 'sdk-trace');
    fs.writeFileSync(path.join(bin, 'uname'), '#!/bin/sh\nprintf Darwin\n', { mode: 0o755 });
    writeRustup(bin);
    fs.writeFileSync(path.join(bin, 'xcrun'), '#!/bin/sh\nprintf "/sdk/%s" "$2"\n', {
      mode: 0o755,
    });
    fs.writeFileSync(
      path.join(bin, 'cargo'),
      '#!/bin/sh\nprintf "%s\\n" "$SDKROOT" >> "$SDK_TRACE"\nif [ "$1" = run ]; then echo "binding generation reached" >&2; exit 42; fi\n',
      { mode: 0o755 },
    );
    const result = spawnSync('bash', ['scripts/build-rust-ios.sh'], {
      cwd: dir,
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: `${bin}${path.delimiter}${process.env.PATH}`,
        SDKROOT: sdkroot,
        SDK_TRACE: trace,
        // The expected trace is the full device + both-simulator build; a
        // caller's simulator-only shell must not narrow it.
        FUTO_IOS_SIM_ARM64_ONLY: '',
        CARGO_TARGET_DIR: path.join(dir, 'target'),
        FUTO_IOS_MIN_FREE_GIB: '0.001',
      },
    });
    expect(result.status, result.stderr).toBe(42);
    expect(result.stderr).toContain('binding generation reached');
    expect(fs.readFileSync(trace, 'utf8').trim().split('\n')).toEqual([
      '/sdk/iphoneos',
      '/sdk/iphonesimulator',
      '/sdk/iphonesimulator',
      '/sdk/macosx',
      '/sdk/macosx',
    ]);
  },
);
