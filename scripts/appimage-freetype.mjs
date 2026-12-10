// The AppImage's FreeType, bundled from the build host.
//
// linuxdeploy leaves FreeType out, so through 2.0.6 the bundled WebKit used the
// host's. Its Skia draws COLRv1 colour glyphs through FreeType structs whose layout
// changed in FreeType 2.13 (FT_ColorStop.stop_offset grew from FT_F2Dot14 to
// FT_Fixed; FT_ColorStopIterator gained read_variable). WebKit built against the
// build host's 2.11 headers, on a host with 2.13 or newer, passed the old 6-byte
// FT_ColorStop to a FreeType that writes the new one, and its web process aborted in
// colrv1_configure_skpaint the first time it drew an emoji from a COLRv1 font
// (Fedora's default Noto-COLRv1.ttf).
//
// bundleFreetype copies the build host's own libfreetype.so.6 (the baseline x86-64
// copy, not an hwcaps one) into usr/lib, with its package's licence files and the
// FreeType Project credit the FreeType License asks for (both in
// usr/share/doc/libfreetype6), so Skia gets the FreeType it was compiled against. Host
// fontconfig and harfbuzz then load it too. Checked for Fedora 45, Arch, Ubuntu 22.04 and
// 24.04: every FreeType function their libraries import exists in 2.11.1. Host harfbuzz
// and cairo do contain COLRv1 paint code compiled for the 2.13 layout; nothing on the
// render path inspected reaches it (WebKit paints through Skia, the bundled Pango 1.50
// only shapes through harfbuzz, the bundled cairo 1.16 has no COLRv1 code).
//
// Known caveat, left as is: host fontconfig scans fonts with the bundled FreeType. On a
// cache miss (a font directory changed since its last scan) it may write the result to
// its configured shared cache ($XDG_CACHE_HOME/fontconfig, by default
// ~/.cache/fontconfig); cache validity checks the directory's mtime, not the FreeType
// that scanned it. FreeType 2.11 cannot read OpenType-SVG glyphs, so an OT-SVG-only
// colour font is cached without its colour flag (FC_COLOR). Another app whose FreeType
// supports OT-SVG and that reuses that cache may then treat the font as monochrome until
// `fc-cache -f` rebuilds the cache with the host's FreeType.

import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { chmod, copyFile, lstat, mkdir, readFile, writeFile } from 'node:fs/promises';
import { basename, join } from 'node:path';

const FREETYPE_LIBRARY = 'libfreetype.so.6';
const FREETYPE_HEADER = '/usr/include/freetype2/freetype/freetype.h';
// Where the licence files and the credit go, whichever package manager supplied them.
export const FREETYPE_DOCS = 'usr/share/doc/libfreetype6';
export const FREETYPE_CREDIT = 'FreeType-credit.txt';

// The baseline x86-64 entry of `ldconfig -p`, e.g.
// "\tlibfreetype.so.6 (libc6,x86-64) => /lib/x86_64-linux-gnu/libfreetype.so.6". An entry
// with an hwcap (glibc-hwcaps/x86-64-v3, ...) runs only on newer CPUs, so it is skipped.
export function libraryPathFromLdconfig(ldconfigOutput, soname) {
  for (const line of ldconfigOutput.split('\n')) {
    const match = /^\s*(\S+) \(([^)]*)\) => (\S.*)$/.exec(line);
    if (match?.[1] !== soname) continue;
    const flags = match[2].split(',').map((flag) => flag.trim());
    if (flags.includes('x86-64') && !flags.some((flag) => flag.startsWith('hwcap'))) {
      return match[3].trim();
    }
  }
  throw new Error(`build host has no baseline x86-64 ${soname} in its ldconfig cache`);
}

// The year of the FreeType release, from the header the build host compiled WebKit against
// (" * Copyright (C) 1996-2021 by").
export function freetypeCopyrightYear(headerText) {
  const match = /Copyright \(C\) \d{4}-(\d{4}) by/.exec(headerText);
  if (!match) throw new Error(`no FreeType copyright year in ${FREETYPE_HEADER}`);
  return match[1];
}

// The credit text FreeType's licence (FTL.TXT §2) asks a binary distribution to carry. It names
// the licence files shipped beside it, which is how a later patch run knows they are all there.
export function freetypeCredit(year, version, licenseNames) {
  return [
    `The FUTO Notes AppImage includes FreeType (${version}).`,
    '',
    `Portions of this software are copyright © ${year} The FreeType`,
    'Project (www.freetype.org).  All rights reserved.',
    '',
    `${LICENSE_FILES_LABEL}${licenseNames.join(', ')}`,
    '',
  ].join('\n');
}

const LICENSE_FILES_LABEL = 'Licence files in this directory: ';

// The licence files a credit names, or [] when it names none.
export function creditedLicenseNames(credit) {
  const line = credit.split('\n').find((text) => text.startsWith(LICENSE_FILES_LABEL));
  return line ? line.slice(LICENSE_FILES_LABEL.length).split(', ').filter(Boolean) : [];
}

function commandOutput(command, args, env) {
  const res = spawnSync(command, args, { encoding: 'utf8', env });
  if (res.status !== 0) {
    const reason = res.error?.message ?? `exit ${res.status}: ${res.stderr.trim()}`;
    throw new Error(`${command} ${args.join(' ')} → ${reason}`);
  }
  return res.stdout.trim();
}

// The build-host package that installed `file`: its exact version and licence files, from dpkg
// (the ubuntu:22.04 CI image), rpm (Fedora) or pacman (Arch), for a developer machine running
// scripts/release-build.mjs.
export function buildHostPackage(file, query) {
  const owner = (command, args) => {
    try {
      return query(command, args);
    } catch {
      return null;
    }
  };
  const debian = owner('dpkg-query', ['-S', file]);
  if (debian) {
    const spec = debian.slice(0, debian.indexOf(': '));
    const name = spec.split(':')[0];
    return {
      name,
      version: query('dpkg-query', ['-W', '-f', '${Version}', spec]),
      licenses: [`/usr/share/doc/${name}/copyright`],
    };
  }
  const rpm = owner('rpm', ['-qf', '--qf', '%{NAME}', file]);
  if (rpm) {
    return {
      name: rpm,
      version: query('rpm', ['-q', '--qf', '%{VERSION}-%{RELEASE}', rpm]),
      licenses: query('rpm', ['-qL', rpm]).split('\n').filter(Boolean),
    };
  }
  const pacman = owner('pacman', ['-Qoq', file]);
  if (pacman) {
    const licenseDir = `/usr/share/licenses/${pacman}/`;
    return {
      name: pacman,
      version: query('pacman', ['-Q', pacman]).split(' ')[1],
      licenses: query('pacman', ['-Qlq', pacman])
        .split('\n')
        .filter((path) => path.startsWith(licenseDir) && !path.endsWith('/')),
    };
  }
  throw new Error(`neither dpkg, rpm nor pacman on the build host owns ${file}`);
}

// `environment` is the patcher's child environment, signing keys removed.
export function findBuildHostFreetype(environment) {
  const query = (command, args) => commandOutput(command, args, environment);
  const library = libraryPathFromLdconfig(query('ldconfig', ['-p']), FREETYPE_LIBRARY);
  return {
    library,
    package: buildHostPackage(realpathSync(library), query),
    year: freetypeCopyrightYear(readFileSync(FREETYPE_HEADER, 'utf8')),
  };
}

async function isNonEmptyFile(path) {
  const file = await lstat(path).catch(() => null);
  return file !== null && file.isFile() && file.size > 0;
}

// The attribution is complete when the doc directory holds the credit and every licence file the
// credit names, each a regular, non-empty file.
async function hasAttribution(extractDir) {
  const docs = join(extractDir, FREETYPE_DOCS);
  const creditPath = join(docs, FREETYPE_CREDIT);
  if (!(await isNonEmptyFile(creditPath))) return false;
  const names = creditedLicenseNames(await readFile(creditPath, 'utf8'));
  const isLicenseFile = (name) =>
    name === basename(name) && name !== FREETYPE_CREDIT && name !== '.' && name !== '..';
  if (names.length === 0 || !names.every(isLicenseFile)) return false;
  for (const name of names) {
    if (!(await isNonEmptyFile(join(docs, name)))) return false;
  }
  return true;
}

// Returns the FreeType it bundled, or null when the AppImage already carries the library with its
// complete attribution; then the build host is not consulted at all. Otherwise a library already
// bundled (by an earlier version of this patch) gets its attribution only if it is the build
// host's.
export async function bundleFreetype(extractDir, findFreetype) {
  const bundled = join(extractDir, 'usr', 'lib', FREETYPE_LIBRARY);
  const hasLibrary = existsSync(bundled);
  if (hasLibrary && (await hasAttribution(extractDir))) return null;
  const freetype = findFreetype();
  const { name, version, licenses } = freetype.package;
  if (licenses.length === 0) throw new Error(`${name} lists no licence files`);
  if (!hasLibrary) {
    await copyFile(freetype.library, bundled);
    await chmod(bundled, 0o644);
  } else if (!(await readFile(bundled)).equals(await readFile(freetype.library))) {
    throw new Error(
      `bundled ${FREETYPE_LIBRARY} has no complete FreeType attribution and differs from the build host's ${freetype.library}`,
    );
  }
  const docs = join(extractDir, FREETYPE_DOCS);
  await mkdir(docs, { recursive: true });
  for (const source of licenses) {
    const target = join(docs, basename(source));
    await copyFile(source, target);
    await chmod(target, 0o644);
  }
  const credit = freetypeCredit(
    freetype.year,
    `${name} ${version}`,
    licenses.map((source) => basename(source)),
  );
  await writeFile(join(docs, FREETYPE_CREDIT), credit, { mode: 0o644 });
  return freetype;
}
