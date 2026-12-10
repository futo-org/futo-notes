#!/usr/bin/env node
// Read-only storage preflight before native Rust builds: inspect the actual
// target volume (or its nearest existing ancestor), never delete a cache.
import { existsSync, statfsSync } from 'node:fs';
import path from 'node:path';

// A cold build compiles every dependency for up to four targets, then lipos and
// packs the slices: a cold dev build ran out of space at lipo with 15 GiB free.
// A warm rebuild rewrites the FFI libraries only.
const WARM_MIN_FREE_GIB = 2;
const COLD_MIN_FREE_GIB = 20;

// The simulator slice every iOS build makes; with `outDir` (the profile's output
// directory) and no library there yet, the build is cold.
function coldLibrary(targetDir, outDir) {
  if (!outDir) return null;
  const lib = path.resolve(targetDir, 'aarch64-apple-ios-sim', outDir, 'libfuto_notes_ffi.a');
  return existsSync(lib) ? null : lib;
}

export function checkIosBuildSpace({ targetDir, outDir, minFreeGiB, statfs = statfsSync }) {
  const cold = coldLibrary(targetDir, outDir);
  minFreeGiB ??= cold ? COLD_MIN_FREE_GIB : WARM_MIN_FREE_GIB;
  if (!Number.isFinite(minFreeGiB) || minFreeGiB <= 0) {
    throw new Error('FUTO_IOS_MIN_FREE_GIB must be a positive number');
  }
  let probe = path.resolve(targetDir);
  while (!existsSync(probe)) {
    const parent = path.dirname(probe);
    if (parent === probe) throw new Error(`No existing ancestor for target ${targetDir}`);
    probe = parent;
  }
  const stats = statfs(probe);
  const availableGiB = (Number(stats.bavail) * Number(stats.bsize)) / 1024 ** 3;
  if (!Number.isFinite(availableGiB)) throw new Error(`Could not read free space for ${probe}`);
  if (availableGiB < minFreeGiB) {
    throw new Error(
      `iOS build storage: ${availableGiB.toFixed(1)} GiB free at ${probe}; minimum ${minFreeGiB} GiB.\n` +
        `Target: ${path.resolve(targetDir)}\n` +
        'Inspect disk usage and run just wt gc --sizes (dry run) before choosing cleanup.\n' +
        'Do not delete a shared target/ cache or user data; obtain approval for expensive cleanup.\n' +
        (cold
          ? `This is a cold build (no ${cold} yet). `
          : 'A cold build may need more than this minimum. ') +
        'Set FUTO_IOS_MIN_FREE_GIB for the planned build.',
    );
  }
  return { probe, availableGiB, minFreeGiB, cold };
}

if (import.meta.main) {
  try {
    const result = checkIosBuildSpace({
      targetDir: process.argv[2] || process.env.CARGO_TARGET_DIR || 'target',
      outDir: process.argv[3],
      minFreeGiB: process.env.FUTO_IOS_MIN_FREE_GIB
        ? Number(process.env.FUTO_IOS_MIN_FREE_GIB)
        : undefined,
    });
    console.log(
      `iOS build storage: ${result.availableGiB.toFixed(1)} GiB free at ${result.probe} (minimum ${result.minFreeGiB} GiB${result.cold ? ', cold build' : ''})`,
    );
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
