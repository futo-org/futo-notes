import { describe, expect, it } from 'vitest';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import {
  appimagetoolExecutionPath,
  cleanAppImageOutput,
  ensureAppimagetool,
  patchAppImage,
  rewriteGtkLaunchHook,
  stripBundledWaylandClients,
  verifySha256,
} from './patch-appimage.mjs';

const FORCED_GDK_BACKEND =
  'export GDK_BACKEND=x11 # Crash with Wayland backend on Wayland - We tested it without it and ended up with this: https://github.com/tauri-apps/tauri/issues/8541';
const APP_CHOOSES_GDK_BACKEND =
  ": 'GDK_BACKEND left unset: FUTO Notes picks the backend before GTK starts (platform_integration.rs)'";
const PATCHED_2_0_0 = 'if [ -z "${GDK_BACKEND+x}" ]; then export GDK_BACKEND=x11,wayland; fi';
const TAURI_BUNDLER_GTK_HOOK =
  [
    '#! /usr/bin/env bash',
    '',
    'gsettings get org.gnome.desktop.interface gtk-theme 2> /dev/null | grep -qi "dark" && GTK_THEME_VARIANT="dark" || GTK_THEME_VARIANT="light"',
    'APPIMAGE_GTK_THEME="${APPIMAGE_GTK_THEME:-"Adwaita:$GTK_THEME_VARIANT"}" # Allow user to override theme (discouraged)',
    '',
    'export APPDIR="${APPDIR:-"$(dirname "$(realpath "$0")")"}" # Workaround to run extracted AppImage',
    'export GTK_DATA_PREFIX="$APPDIR"',
    'export GTK_THEME="$APPIMAGE_GTK_THEME" # Custom themes are broken',
    FORCED_GDK_BACKEND,
    'export XDG_DATA_DIRS="$APPDIR/usr/share:/usr/share:$XDG_DATA_DIRS" # g_get_system_data_dirs() from GLib',
  ].join('\n') + '\n';

const UBUNTU_WEBKIT_HELPER_DIR = 'usr/lib/x86_64-linux-gnu/webkit2gtk-4.1';
const REPORTING_WEBKIT_HELPER = '#!/bin/sh\nprintf "%s\\n" "$LD_LIBRARY_PATH" "$@"\n';

// Stands in for the build host's FreeType and the package that installed it. The library is
// reached through a symlink, as ldconfig's libfreetype.so.6 is.
function buildHostFreetype(root) {
  writeFileSync(join(root, 'libfreetype.so.6.18.1'), 'build host freetype 2.11.1');
  symlinkSync('libfreetype.so.6.18.1', join(root, 'libfreetype.so.6'));
  writeFileSync(join(root, 'copyright'), 'FreeType Project licence');
  return () => ({
    library: join(root, 'libfreetype.so.6'),
    package: {
      name: 'libfreetype6',
      version: '2.11.1+dfsg-1ubuntu0.4',
      licenses: [join(root, 'copyright')],
    },
    year: '2021',
  });
}

// What the runtime's --appimage-extract leaves: every directory 0700.
function writeExtractedAppImage(extractDir, helperDir = UBUNTU_WEBKIT_HELPER_DIR) {
  mkdirSync(join(extractDir, 'apprun-hooks'), { recursive: true, mode: 0o700 });
  mkdirSync(join(extractDir, 'usr/lib'), { recursive: true, mode: 0o700 });
  mkdirSync(join(extractDir, helperDir), { recursive: true, mode: 0o700 });
  writeFileSync(join(extractDir, 'apprun-hooks/linuxdeploy-plugin-gtk.sh'), TAURI_BUNDLER_GTK_HOOK);
  writeFileSync(join(extractDir, 'usr/lib/libwayland-client.so.0'), 'bundled');
  for (const helper of ['WebKitWebProcess', 'WebKitNetworkProcess']) {
    writeFileSync(join(extractDir, helperDir, helper), REPORTING_WEBKIT_HELPER, {
      mode: 0o755,
    });
  }
}

describe('rewriteGtkLaunchHook', () => {
  it('replaces tauri-bundler forced X11 with a no-op, leaving the backend to the app', () => {
    const result = rewriteGtkLaunchHook(TAURI_BUNDLER_GTK_HOOK);

    expect(result).toContain(
      TAURI_BUNDLER_GTK_HOOK.replace(FORCED_GDK_BACKEND, APP_CHOOSES_GDK_BACKEND).trimEnd(),
    );
  });

  it('rewrites every forced line when the hook contains duplicates', () => {
    const duplicated = TAURI_BUNDLER_GTK_HOOK + '\n' + FORCED_GDK_BACKEND + '\n';

    const result = rewriteGtkLaunchHook(duplicated);

    expect(result).not.toContain(FORCED_GDK_BACKEND);
    expect(result.split(APP_CHOOSES_GDK_BACKEND).length - 1).toBe(2);
  });

  it('gives a hook an earlier patch wrote the same result as a fresh one', () => {
    for (const earlier of [
      'if [ -z "${GDK_BACKEND+x}" ]; then export GDK_BACKEND=wayland,x11; fi',
      PATCHED_2_0_0,
      APP_CHOOSES_GDK_BACKEND,
    ]) {
      const hook = TAURI_BUNDLER_GTK_HOOK.replace(FORCED_GDK_BACKEND, earlier);

      expect(rewriteGtkLaunchHook(hook)).toBe(rewriteGtkLaunchHook(TAURI_BUNDLER_GTK_HOOK));
    }
  });

  it('rejects an unrecognized hook so packaging fails loudly', () => {
    const unrecognizedHook = '#! /usr/bin/env bash\nexport GTK_THEME="$APPIMAGE_GTK_THEME"\n';

    expect(() => rewriteGtkLaunchHook(unrecognizedHook)).toThrow(
      /^GTK launch hook did not contain the expected forced backend line/,
    );
  });

  it('rejects an unknown active backend assignment beside the no-op', () => {
    const hook = [
      '#! /usr/bin/env bash',
      APP_CHOOSES_GDK_BACKEND,
      'export GDK_BACKEND=wayland',
    ].join('\n');

    expect(() => rewriteGtkLaunchHook(hook)).toThrow(
      /^GTK launch hook did not contain the expected forced backend line/,
    );
  });

  it('rejects an extra active backend assignment beside a recognized line', () => {
    const hook = [PATCHED_2_0_0, 'export GDK_BACKEND=wayland'].join('\n');

    expect(() => rewriteGtkLaunchHook(hook)).toThrow(
      /^GTK launch hook did not contain the expected forced backend line/,
    );
  });

  it('rewrites quoted and whitespace-varied forced X11 assignments', () => {
    const variants = [
      'GDK_BACKEND = "x11"',
      "export GDK_BACKEND='x11'",
      '  export   GDK_BACKEND = x11  # generated hook',
    ].join('\n');

    const result = rewriteGtkLaunchHook(variants);

    expect(result).not.toMatch(/GDK_BACKEND\s*=\s*["']?x11["']?\s*(?:#.*)?$/m);
    expect(result.split(APP_CHOOSES_GDK_BACKEND)).toHaveLength(4);
  });
});

describe('rewritten launch hook', () => {
  // As AppRun runs it: sourced under set -e, then exec of the app.
  function environmentAfterHook(launchEnvironment) {
    const hook = rewriteGtkLaunchHook(FORCED_GDK_BACKEND + '\n');
    const result = spawnSync('bash', ['-c', `set -e\n${hook}\nexec env`], {
      encoding: 'utf8',
      env: { PATH: process.env.PATH, ...launchEnvironment },
    });
    expect(result.status, result.stderr).toBe(0);
    return Object.fromEntries(
      result.stdout
        .split('\n')
        .filter(Boolean)
        .map((line) => [line.slice(0, line.indexOf('=')), line.slice(line.indexOf('=') + 1)]),
    );
  }

  it('leaves GDK_BACKEND unset so the app picks the backend', () => {
    expect(environmentAfterHook({}).GDK_BACKEND).toBeUndefined();
  });

  it('stays valid shell when the forced line was the only command in a branch', () => {
    const hook = ['if true; then', `  ${FORCED_GDK_BACKEND}`, 'fi', ''].join('\n');
    const rewritten = rewriteGtkLaunchHook(hook);

    expect(rewritten).not.toContain(FORCED_GDK_BACKEND);
    const check = spawnSync('bash', ['-n'], { input: rewritten, encoding: 'utf8' });
    expect(check.status, check.stderr).toBe(0);
  });

  it('preserves a user-selected backend', () => {
    expect(environmentAfterHook({ GDK_BACKEND: 'wayland' }).GDK_BACKEND).toBe('wayland');
  });

  it('moves the activation token into DESKTOP_STARTUP_ID when a launcher dropped it', () => {
    const launches = [
      { XDG_ACTIVATION_TOKEN: 'gnome-shell/FUTO Notes/1-0_TIME1' },
      { XDG_ACTIVATION_TOKEN: 'token_TIME1', DESKTOP_STARTUP_ID: 'launcher_TIME2' },
      {},
    ];

    const startupIds = launches.map((launch) => {
      const environment = environmentAfterHook(launch);
      return [environment.DESKTOP_STARTUP_ID, environment.XDG_ACTIVATION_TOKEN];
    });

    expect(startupIds).toEqual([
      ['gnome-shell/FUTO Notes/1-0_TIME1', undefined],
      ['launcher_TIME2', undefined],
      [undefined, undefined],
    ]);
  });

  it('leaves an already-rewritten hook byte-identical', () => {
    const rewrittenHook = rewriteGtkLaunchHook(TAURI_BUNDLER_GTK_HOOK);

    expect(rewriteGtkLaunchHook(rewrittenHook)).toBe(rewrittenHook);
  });
});

describe('stripBundledWaylandClients', () => {
  it('removes every bundled client library regardless of AppDir location', async () => {
    const root = await mkdtemp(join(tmpdir(), 'futo-appimage-test-'));
    const paths = [
      join(root, 'usr/lib/libwayland-client.so.0'),
      join(root, 'usr/lib/x86_64-linux-gnu/libwayland-client.so.0.22.0'),
      join(root, 'lib/libwayland-client.so.0'),
    ];
    try {
      for (const path of paths) {
        await mkdir(dirname(path), { recursive: true });
        await writeFile(path, 'bundled');
      }

      const removed = await stripBundledWaylandClients(root);

      expect(removed.sort()).toEqual(paths.sort());
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });
});

describe('AppImage patch orchestration', () => {
  it('extracts, rewrites, strips, and repacks without exposing signing secrets', async () => {
    const root = await mkdtemp(join(tmpdir(), 'futo-appimage-flow-test-'));
    const target = join(root, 'FUTO-Notes.AppImage');
    const childEnvironments = [];
    try {
      await writeFile(target, 'unpatched');

      await patchAppImage(target, {
        environment: {
          PATH: '/usr/bin',
          TAURI_SIGNING_PRIVATE_KEY: 'production-secret',
          TAURI_SIGNING_PRIVATE_KEY_PASSWORD: 'production-password',
        },
        ensureTool: async () => '/pinned/appimagetool',
        // The package probes are child processes too.
        findFreetype(environment) {
          childEnvironments.push(environment);
          return buildHostFreetype(root)();
        },
        execute(command, args, options) {
          childEnvironments.push(options.env);
          if (command === target) {
            writeExtractedAppImage(join(root, 'squashfs-root'));
            return;
          }

          expect(command).toBe('/pinned/appimagetool');
          const extractDir = args[0];
          const hook = readFileSync(
            join(extractDir, 'apprun-hooks/linuxdeploy-plugin-gtk.sh'),
            'utf8',
          );
          expect(hook).toContain(APP_CHOOSES_GDK_BACKEND);
          expect(hook).not.toContain(FORCED_GDK_BACKEND);
          expect(existsSync(join(extractDir, 'usr/lib/libwayland-client.so.0'))).toBe(false);
          // Skia in the bundled WebKit needs the FreeType it was compiled against (2.11
          // on ubuntu:22.04), not the host's: 2.13 changed its COLRv1 struct layout.
          const bundledFreetype = join(extractDir, 'usr/lib/libfreetype.so.6');
          expect(lstatSync(bundledFreetype).isFile()).toBe(true);
          expect(readFileSync(bundledFreetype, 'utf8')).toBe('build host freetype 2.11.1');
          expect(
            readFileSync(join(extractDir, 'usr/share/doc/libfreetype6/copyright'), 'utf8'),
          ).toBe('FreeType Project licence');
          expect(
            existsSync(join(extractDir, 'usr/share/doc/libfreetype6/FreeType-credit.txt')),
          ).toBe(true);
          writeFileSync(args[1], 'repacked');
        },
      });

      expect(readFileSync(target, 'utf8')).toBe('repacked');
      expect(childEnvironments).toHaveLength(3);
      for (const environment of childEnvironments) {
        expect(environment.PATH).toBe('/usr/bin');
        expect(environment.TAURI_SIGNING_PRIVATE_KEY).toBeUndefined();
        expect(environment.TAURI_SIGNING_PRIVATE_KEY_PASSWORD).toBeUndefined();
      }
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });

  it('runs each WebKit helper with the AppImage libraries and repacks directories 0755', async () => {
    for (const helperDir of [UBUNTU_WEBKIT_HELPER_DIR, 'usr/libexec/webkit2gtk-4.1']) {
      const root = await mkdtemp(join(tmpdir(), 'futo-appimage-webkit-helper-test-'));
      const target = join(root, 'FUTO-Notes.AppImage');
      const extractDir = join(root, 'squashfs-root');
      const helperOutputs = [];
      let directoryModes;
      try {
        await writeFile(target, 'unpatched');

        await patchAppImage(target, {
          ensureTool: async () => '/pinned/appimagetool',
          findFreetype: buildHostFreetype(root),
          execute(command, args) {
            if (command === target) {
              writeExtractedAppImage(extractDir, helperDir);
              return;
            }

            const appDir = args[0];
            directoryModes = ['', 'apprun-hooks', 'usr', 'usr/lib', helperDir].map(
              (directory) => statSync(join(appDir, directory)).mode & 0o777,
            );
            // WebKit starts its helpers by a path relative to usr/, where AppRun leaves the app.
            for (const { helper, libraryPath } of [
              { helper: 'WebKitWebProcess', libraryPath: undefined },
              { helper: 'WebKitNetworkProcess', libraryPath: '/opt/user/lib' },
            ]) {
              const result = spawnSync(
                `././/${helperDir.slice('usr/'.length)}/${helper}`,
                ['--fd', 'two words'],
                {
                  cwd: join(appDir, 'usr'),
                  encoding: 'utf8',
                  env: { PATH: process.env.PATH, APPDIR: appDir, LD_LIBRARY_PATH: libraryPath },
                },
              );
              helperOutputs.push(result.stdout || result.stderr);
            }
            writeFileSync(args[1], 'repacked');
          },
        });

        expect(helperOutputs, helperDir).toEqual([
          `${extractDir}/usr/lib\n--fd\ntwo words\n`,
          `${extractDir}/usr/lib:/opt/user/lib\n--fd\ntwo words\n`,
        ]);
        expect(directoryModes, helperDir).toEqual([0o755, 0o755, 0o755, 0o755, 0o755]);
      } finally {
        await rm(root, { recursive: true, force: true });
      }
    }
  });

  it('fails without repacking when a WebKit helper is missing', async () => {
    const root = await mkdtemp(join(tmpdir(), 'futo-appimage-missing-helper-test-'));
    const target = join(root, 'FUTO-Notes.AppImage');
    const extractDir = join(root, 'squashfs-root');
    try {
      await writeFile(target, 'unpatched');

      await expect(
        patchAppImage(target, {
          ensureTool: async () => '/pinned/appimagetool',
          findFreetype: buildHostFreetype(root),
          execute(command) {
            if (command !== target) throw new Error('repacked without a WebKit helper');
            writeExtractedAppImage(extractDir);
            rmSync(join(extractDir, UBUNTU_WEBKIT_HELPER_DIR, 'WebKitNetworkProcess'));
          },
        }),
      ).rejects.toThrow(/^WebKit helper missing: WebKitNetworkProcess$/);

      expect(readFileSync(target, 'utf8')).toBe('unpatched');
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });

  it('keeps the original artifact when extracted-directory cleanup fails', async () => {
    const root = await mkdtemp(join(tmpdir(), 'futo-appimage-cleanup-failure-test-'));
    const target = join(root, 'FUTO-Notes.AppImage');
    const extractDir = join(root, 'squashfs-root');
    let hasRepacked = false;
    try {
      await writeFile(target, 'unpatched');

      await expect(
        patchAppImage(target, {
          ensureTool: async () => '/pinned/appimagetool',
          findFreetype: buildHostFreetype(root),
          execute(command, args) {
            if (command === target) {
              writeExtractedAppImage(extractDir);
              return;
            }

            writeFileSync(args[1], 'repacked');
            hasRepacked = true;
          },
          async removePath(path, options) {
            if (path === extractDir && hasRepacked) {
              throw new Error('injected cleanup failure');
            }
            await rm(path, options);
          },
        }),
      ).rejects.toThrow(/injected cleanup failure/);

      expect(readFileSync(target, 'utf8')).toBe('unpatched');
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });

  it('rejects tool bytes that do not match the pinned checksum', () => {
    expect(() => verifySha256(Buffer.from('downloaded bytes'), '0'.repeat(64))).toThrow(
      /appimagetool checksum mismatch/,
    );
  });

  it('opens verified tool bytes once and reuses only a checksum-valid cache entry', async () => {
    const cacheDir = await mkdtemp(join(tmpdir(), 'futo-appimagetool-cache-test-'));
    const bytes = Buffer.from('verified appimagetool fixture');
    const expectedSha256 = createHash('sha256').update(bytes).digest('hex');
    let downloads = 0;
    const fetchImpl = async () => {
      downloads += 1;
      return {
        ok: true,
        arrayBuffer: async () =>
          bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
      };
    };
    const options = {
      cacheDir,
      expectedSha256,
      fetchImpl,
      toolName: 'appimagetool-test',
      url: 'https://example.invalid/appimagetool',
    };
    try {
      const downloaded = await ensureAppimagetool(options);
      await downloaded.close();
      const cached = await ensureAppimagetool({
        ...options,
        fetchImpl: async () => {
          throw new Error('valid cache should not redownload');
        },
      });
      await cached.close();
      expect(downloads).toBe(1);

      await writeFile(join(cacheDir, 'appimagetool-test'), 'tampered');
      await expect(ensureAppimagetool(options)).rejects.toThrow(/appimagetool checksum mismatch/);
      expect(downloads).toBe(1);
    } finally {
      await rm(cacheDir, { recursive: true, force: true });
    }
  });

  it.runIf(process.platform === 'linux')(
    'executes the verified open tool descriptor instead of reopening its pathname',
    async () => {
      const cacheDir = await mkdtemp(join(tmpdir(), 'futo-appimagetool-execution-test-'));
      const bytes = await readFile('/bin/true');
      const expectedSha256 = createHash('sha256').update(bytes).digest('hex');
      try {
        const tool = await ensureAppimagetool({
          cacheDir,
          expectedSha256,
          fetchImpl: async () => ({
            ok: true,
            arrayBuffer: async () =>
              bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
          }),
          toolName: 'verified-tool',
          url: 'https://example.invalid/verified-tool',
        });
        try {
          const result = spawnSync(appimagetoolExecutionPath(tool));
          expect(result.status, result.stderr?.toString()).toBe(0);
        } finally {
          await tool.close();
        }
      } finally {
        await rm(cacheDir, { recursive: true, force: true });
      }
    },
  );

  it('removes cached AppImage output before a new bundle build', async () => {
    const root = await mkdtemp(join(tmpdir(), 'futo-appimage-output-test-'));
    const output = join(root, 'target/release/bundle/appimage');
    try {
      await mkdir(output, { recursive: true });
      await writeFile(join(output, 'FUTO-Notes-old.AppImage'), 'stale');

      await cleanAppImageOutput(output);

      expect(existsSync(output)).toBe(false);
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });

  it('refuses to clean a directory broader than the generated AppImage output', async () => {
    const root = await mkdtemp(join(tmpdir(), 'futo-appimage-clean-safety-test-'));
    try {
      await expect(cleanAppImageOutput(root)).rejects.toThrow(
        /refusing to clean non-AppImage output directory/,
      );
      expect(existsSync(root)).toBe(true);
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });
});
