#!/usr/bin/env node
// Post-bundle fixes for tauri-bundler's AppImage; each is numbered below.
//
// 1. linuxdeploy copies `libwayland-client.so.0` from the build base into the
// AppImage. At runtime the *host* provides libEGL (Mesa 26). Mesa 26 needs a
// libwayland-client whose ABI matches the host's libEGL, but the Ubuntu copy
// doesn't — so
// `eglGetPlatformDisplay(EGL_PLATFORM_WAYLAND_KHR, …)` fails and WebKit aborts
// with "Could not create default EGL display: EGL_BAD_PARAMETER. Aborting…"
// before rendering anything. Reproduced against v1.2.0 on CachyOS (Mesa 26).
//
// Deleting the bundled copy lets the ld.so loader pick up the host's
// libwayland-client, which always matches the host's libEGL because they ship
// together. All distros we target (Ubuntu 22.04+, Debian 12+, Fedora 40+,
// Arch, CachyOS) provide a compatible libwayland-client in the default
// library path.
//
// 2. tauri-bundler 2.9.4 generates an AppRun GTK hook that unconditionally
// exports GDK_BACKEND=x11 because of tauri-apps/tauri#8541. That puts every
// AppImage under XWayland and overrides explicit user choices. Replace it with
// a no-op `:` command (a command, not a comment, so a hook whose forced line
// is the only one in an if branch stays valid shell) and leave GDK_BACKEND unset: the app picks the backend itself
// before GTK starts (platform_integration.rs), the same way for deb, rpm and
// AppImage — native Wayland first, X11 where there is no Wayland compositor —
// and a user's own GDK_BACKEND still wins. Native Wayland needs
// the bundled library removed above.
//
// 3. tauri-bundler's AppRun points LD_LIBRARY_PATH into the AppImage, and the
// app drops it so host programs it starts load host libraries
// (platform_integration/appimage_library_path.rs). WebKit's helper processes
// find libwebkit2gtk only through it, so each helper becomes a launcher that
// puts it back and runs the helper, renamed <name>.bin.
//
// 4. Directories are repacked 0755 (restoreDirectoryModes).
//
// 5. GNOME launches an app with one id in both XDG_ACTIVATION_TOKEN and
// DESKTOP_STARTUP_ID, and AppImageLauncher drops DESKTOP_STARTUP_ID before it
// runs an AppImage. GTK reads only that one; under XWayland the window then never
// ended the launch, and GNOME showed a generic icon or no dock entry until the
// launch timed out. The GTK hook moves the token into it, as GTK consumes its own
// variable: nothing in the AppImage reads the token, and a copy left behind would
// hand an in-app restart a spent id. The app cannot do this: libgdk-3 reads the
// variable as it loads, before main.
//
// 6. The AppImage carries the build host's FreeType, so the bundled WebKit's Skia
// runs on the FreeType it was compiled against: see appimage-freetype.mjs.
//
// This only applies to Linux AppImages. .deb / .rpm link against the host
// webkit2gtk + libwayland and never had the library problem.
//
// Usage:
//   node scripts/patch-appimage.mjs <path/to/FUTO-Notes-x.y.z-x86_64.AppImage>
//   node scripts/patch-appimage.mjs --dir target/release/bundle/appimage

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { constants, existsSync, readdirSync } from 'node:fs';
import { chmod, mkdir, open, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';

import { bundleFreetype, findBuildHostFreetype } from './appimage-freetype.mjs';

const FORCED_GDK_BACKEND =
  'export GDK_BACKEND=x11 # Crash with Wayland backend on Wayland - We tested it without it and ended up with this: https://github.com/tauri-apps/tauri/issues/8541';
const APP_CHOOSES_GDK_BACKEND =
  ": 'GDK_BACKEND left unset: FUTO Notes picks the backend before GTK starts (platform_integration.rs)'";
// Lines earlier versions of this patcher wrote; an AppImage patched then is
// rewritten like a forced line.
const LEGACY_PATCHED_GDK_BACKEND = [
  'if [ -z "${GDK_BACKEND+x}" ]; then export GDK_BACKEND=wayland,x11; fi',
  'if [ -z "${GDK_BACKEND+x}" ]; then export GDK_BACKEND=x11,wayland; fi',
];
const FORCED_GDK_BACKEND_PATTERN =
  /^[ \t]*(?:export[ \t]+)?GDK_BACKEND[ \t]*=[ \t]*(?:"x11"|'x11'|x11)[ \t]*(?:#.*)?$/gm;
const STARTUP_ID_FROM_ACTIVATION_TOKEN =
  'if [ -z "${DESKTOP_STARTUP_ID-}" ] && [ -n "${XDG_ACTIVATION_TOKEN-}" ]; then export DESKTOP_STARTUP_ID="$XDG_ACTIVATION_TOKEN"; fi; unset XDG_ACTIVATION_TOKEN';
const WAYLAND_CLIENT_LIBRARY_PATTERN = /^libwayland-client\.so(?:\.|$)/;
const WEBKIT_HELPERS = ['WebKitWebProcess', 'WebKitNetworkProcess'];
const WEBKIT_HELPER_LAUNCHER =
  '#!/bin/sh\nLD_LIBRARY_PATH="$APPDIR/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" exec "$0.bin" "$@"\n';
const APPIMAGETOOL_VERSION = '1.9.1';
const APPIMAGETOOL_SHA256 = 'ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0';
const APPIMAGETOOL_URL = `https://github.com/AppImage/appimagetool/releases/download/${APPIMAGETOOL_VERSION}/appimagetool-x86_64.AppImage`;

export function rewriteGtkLaunchHook(hookText) {
  let text = hookText.replaceAll(FORCED_GDK_BACKEND_PATTERN, APP_CHOOSES_GDK_BACKEND);
  for (const legacy of LEGACY_PATCHED_GDK_BACKEND) {
    text = text.replaceAll(legacy, APP_CHOOSES_GDK_BACKEND);
  }
  const lines = text.split(/\r?\n/);
  const isMarker = (line) => line.trim() === APP_CHOOSES_GDK_BACKEND;
  const hasOtherBackendLine = lines.some(
    (line) => !line.trimStart().startsWith('#') && !isMarker(line) && line.includes('GDK_BACKEND'),
  );
  if (hasOtherBackendLine || !lines.some(isMarker)) {
    throw new Error(
      `GTK launch hook did not contain the expected forced backend line: ${FORCED_GDK_BACKEND}`,
    );
  }
  if (text.includes(STARTUP_ID_FROM_ACTIVATION_TOKEN)) {
    return text;
  }
  return `${text.trimEnd()}\n${STARTUP_ID_FROM_ACTIVATION_TOKEN}\n`;
}

export async function stripBundledWaylandClients(extractDir) {
  // Remove every bundled ABI/link name from the AppDir so a relocated copy
  // cannot silently defeat the host-library fallback.
  const removed = [];
  for (const entry of await readdir(extractDir, { recursive: true, withFileTypes: true })) {
    if (entry.isDirectory() || !WAYLAND_CLIENT_LIBRARY_PATTERN.test(entry.name)) continue;
    const path = join(entry.parentPath, entry.name);
    await rm(path);
    removed.push(path);
  }
  return removed;
}

// Found by name: the bundle keeps the build host's layout (usr/lib/x86_64-linux-gnu on
// Ubuntu, usr/libexec on Fedora, usr/lib on Arch).
async function installWebKitHelperLaunchers(extractDir) {
  const helpers = (await readdir(extractDir, { recursive: true, withFileTypes: true })).filter(
    (entry) => entry.isFile() && WEBKIT_HELPERS.includes(entry.name),
  );
  for (const name of WEBKIT_HELPERS) {
    if (!helpers.some((helper) => helper.name === name)) {
      throw new Error(`WebKit helper missing: ${name}`);
    }
  }
  let changed = false;
  for (const helper of helpers) {
    const launcherPath = join(helper.parentPath, helper.name);
    if (existsSync(`${launcherPath}.bin`)) continue;
    await rename(launcherPath, `${launcherPath}.bin`);
    await writeFile(launcherPath, WEBKIT_HELPER_LAUNCHER);
    await chmod(launcherPath, 0o755);
    changed = true;
  }
  return changed;
}

// The runtime's --appimage-extract creates every directory 0700, whatever the AppImage
// stores, and appimagetool packs the modes it finds.
async function restoreDirectoryModes(extractDir) {
  await chmod(extractDir, 0o755);
  for (const entry of await readdir(extractDir, { recursive: true, withFileTypes: true })) {
    if (entry.isDirectory()) await chmod(join(entry.parentPath, entry.name), 0o755);
  }
}

function log(msg) {
  console.log(`[patch-appimage] ${msg}`);
}

function run(cmd, args, opts = {}) {
  const res = spawnSync(cmd, args, { stdio: 'inherit', ...opts });
  if (res.status !== 0) {
    throw new Error(`${cmd} ${args.join(' ')} → exit ${res.status}`);
  }
}

function childEnvironment(environment, overrides = {}) {
  const child = { ...environment, ...overrides };
  delete child.TAURI_SIGNING_PRIVATE_KEY;
  delete child.TAURI_SIGNING_PRIVATE_KEY_PASSWORD;
  return child;
}

function findAppImage(dirPath) {
  const entries = readdirSync(dirPath)
    .filter((f) => f.toLowerCase().endsWith('.appimage'))
    .map((f) => join(dirPath, f));
  if (entries.length === 0) throw new Error(`no .AppImage in ${dirPath}`);
  if (entries.length > 1) {
    throw new Error(
      `multiple .AppImage files in ${dirPath}; pass one explicitly:\n  ${entries.join('\n  ')}`,
    );
  }
  return entries[0];
}

export function verifySha256(bytes, expected) {
  const actual = createHash('sha256').update(bytes).digest('hex');
  if (actual !== expected) {
    throw new Error(`appimagetool checksum mismatch: expected ${expected}, received ${actual}`);
  }
}

async function openVerifiedAppimagetool(path, expectedSha256) {
  const handle = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW);
  try {
    verifySha256(await handle.readFile(), expectedSha256);
    return handle;
  } catch (error) {
    await handle.close();
    throw error;
  }
}

export async function ensureAppimagetool({
  cacheDir = join(tmpdir(), 'futo-notes-appimagetool'),
  expectedSha256 = APPIMAGETOOL_SHA256,
  fetchImpl = fetch,
  toolName = `appimagetool-${APPIMAGETOOL_VERSION}`,
  url = APPIMAGETOOL_URL,
} = {}) {
  // Ubuntu doesn't package appimagetool. Use one immutable release asset and
  // keep the verified file descriptor open through execution so a pathname
  // swap cannot replace the bytes between verification and exec.
  await mkdir(cacheDir, { recursive: true });
  const target = join(cacheDir, toolName);
  if (existsSync(target)) {
    return openVerifiedAppimagetool(target, expectedSha256);
  }

  log(`downloading pinned appimagetool ${APPIMAGETOOL_VERSION} from ${url}`);
  const res = await fetchImpl(url, { redirect: 'follow' });
  if (!res.ok) throw new Error(`fetch failed: ${res.status} ${res.statusText}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  verifySha256(bytes, expectedSha256);
  const download = `${target}.${process.pid}.download`;
  await writeFile(download, bytes);
  await chmod(download, 0o755);
  await rename(download, target);
  return openVerifiedAppimagetool(target, expectedSha256);
}

export function appimagetoolExecutionPath(tool) {
  return `/proc/self/fd/${tool.fd}`;
}

export async function cleanAppImageOutput(outputDir) {
  const resolvedOutput = resolve(outputDir);
  const expectedSuffix = ['target', 'release', 'bundle', 'appimage'].join(sep);
  if (!resolvedOutput.endsWith(`${sep}${expectedSuffix}`)) {
    throw new Error(`refusing to clean non-AppImage output directory ${resolvedOutput}`);
  }
  await rm(resolvedOutput, { recursive: true, force: true });
  if (existsSync(resolvedOutput)) {
    throw new Error(`failed to clean AppImage output directory ${resolvedOutput}`);
  }
}

export async function patchAppImage(
  targetPath,
  {
    environment = process.env,
    ensureTool = ensureAppimagetool,
    execute = run,
    findFreetype = findBuildHostFreetype,
    removePath = rm,
  } = {},
) {
  if (!existsSync(targetPath)) throw new Error(`not found: ${targetPath}`);

  log(`patching ${targetPath}`);
  const workDir = dirname(targetPath);
  const extractDir = join(workDir, 'squashfs-root');
  if (existsSync(extractDir)) {
    await removePath(extractDir, { recursive: true, force: true });
  }

  await chmod(targetPath, 0o755);

  execute(targetPath, ['--appimage-extract'], {
    cwd: workDir,
    stdio: 'pipe',
    env: childEnvironment(environment, { APPIMAGE_EXTRACT_AND_RUN: '1' }),
  });
  if (!existsSync(extractDir)) {
    throw new Error(`extraction did not produce ${extractDir}`);
  }

  const stripped = await stripBundledWaylandClients(extractDir);
  for (const path of stripped) {
    log(`removed ${path.slice(extractDir.length + 1)}`);
  }
  if (stripped.length === 0) {
    log('no bundled libwayland-client copies found');
  }

  const gtkHookPath = join(extractDir, 'apprun-hooks', 'linuxdeploy-plugin-gtk.sh');
  if (!existsSync(gtkHookPath)) {
    throw new Error(
      `GTK launch hook missing at ${gtkHookPath}; expected line: ${FORCED_GDK_BACKEND}`,
    );
  }
  const gtkHook = await readFile(gtkHookPath, 'utf8');
  const rewrittenHook = rewriteGtkLaunchHook(gtkHook);
  const hookChanged = rewrittenHook !== gtkHook;
  if (hookChanged) {
    await writeFile(gtkHookPath, rewrittenHook);
    log('rewrote the GTK launch hook');
  } else {
    log('GTK launch hook already rewritten');
  }

  const helpersChanged = await installWebKitHelperLaunchers(extractDir);
  if (helpersChanged) {
    log('put a library-path launcher in front of each WebKit helper');
  }

  const freetype = await bundleFreetype(extractDir, () =>
    findFreetype(childEnvironment(environment)),
  );
  if (freetype) {
    log(`bundled ${freetype.library}: ${freetype.package.name} ${freetype.package.version}`);
  }

  if (stripped.length === 0 && !hookChanged && !helpersChanged && !freetype) {
    log('AppImage already patched — leaving original in place');
    await removePath(extractDir, { recursive: true, force: true });
    return;
  }

  await restoreDirectoryModes(extractDir);

  const appimagetool = await ensureTool();
  const appimagetoolPath =
    typeof appimagetool === 'string' ? appimagetool : appimagetoolExecutionPath(appimagetool);
  log(`repacking with ${appimagetoolPath}`);
  const tmpOut = `${targetPath}.patched`;
  if (existsSync(tmpOut)) await removePath(tmpOut);
  // ARCH=x86_64 is required when running appimagetool without a .DirIcon arch hint.
  // APPIMAGE_EXTRACT_AND_RUN=1 lets appimagetool (itself an AppImage) work in
  // containers / sandboxes that don't have fusermount (e.g. ubuntu:22.04 CI image).
  try {
    execute(appimagetoolPath, [extractDir, tmpOut], {
      cwd: workDir,
      env: childEnvironment(environment, {
        ARCH: 'x86_64',
        APPIMAGE_EXTRACT_AND_RUN: '1',
      }),
    });
  } finally {
    if (typeof appimagetool !== 'string') await appimagetool.close();
  }

  // Keep the original artifact intact until cleanup succeeds, then atomically
  // replace it with the patched output.
  await removePath(extractDir, { recursive: true, force: true });
  await rename(tmpOut, targetPath);
  await chmod(targetPath, 0o755);
  log(`done: ${targetPath}`);
}

async function main() {
  const args = process.argv.slice(2);
  let cleanDir = null;
  let targetPath = null;
  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === '--clean-dir') {
      const dir = args[i + 1];
      if (!dir) throw new Error('--clean-dir requires a path');
      cleanDir = resolve(dir);
      i += 1;
    } else if (args[i] === '--dir') {
      const dir = args[i + 1];
      if (!dir) throw new Error('--dir requires a path');
      targetPath = findAppImage(resolve(dir));
      i += 1;
    } else if (!args[i].startsWith('-')) {
      targetPath = resolve(args[i]);
    }
  }
  if (cleanDir) {
    if (targetPath) throw new Error('--clean-dir cannot be combined with an AppImage target');
    await cleanAppImageOutput(cleanDir);
    log(`cleaned ${cleanDir}`);
    return;
  }
  if (!targetPath) {
    console.error(
      'usage: node scripts/patch-appimage.mjs <appimage> | --dir <bundle_dir> | --clean-dir <bundle_dir>',
    );
    process.exit(2);
  }
  await patchAppImage(targetPath);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((err) => {
    console.error(`[patch-appimage] FAILED: ${err.message}`);
    process.exit(1);
  });
}
