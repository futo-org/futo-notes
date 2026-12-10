// Do not re-derive the slot elsewhere: a fork points a live worktree at another's
// claimed devices and running servers. scripts/drift-check.mjs scans for copies.
import { createHash } from 'node:crypto';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SLOTS = 50;

// Disjoint ranges, so one worktree can run every service at once.
// tauriVite is `just tauri-dev`'s server; web is `pnpm run dev`/playwright.
export const PORT_BASES = {
  tauriVite: 5200,
  web: 5250,
  sync: 3100,
  // tests/sync-integration.mjs runs its dev-mode server on syncIntegration.
  // syncIntegrationHosted was the stand-in server's; the hosted scenarios now
  // run against the hosted test stack's own band (HOSTED_STACK_BAND below), and
  // this stays reserved because `just wt new` publishes it.
  syncIntegration: 3150,
  syncIntegrationHosted: 3200,
  // Each bridge scans base..base+99. A disjoint 100-port band per slot keeps
  // its bound port stable across restarts, even when another slot's base is busy.
  mcp: 9223,
  // `just coin-tuner`'s static server. Clear of web (5250+) so the tuner and a
  // dev server can be up at once, which is the normal case: you tune the coin
  // against the real app beside it.
  coinTuner: 5300,
  // Debug crash/feedback collectors must not receive another worktree's traffic.
  crashlog: 5100,
  // The native shells' debug puppet listener (apps/ios PuppetServer.swift):
  // one loopback port per worktree, so parallel checkouts never drive each
  // other's simulator. Desktop has no separate port; futo-puppet reaches it
  // through the mcp bridge above.
  puppet: 9430,
  // Android's listener gets its OWN host port, because a simulator shares the
  // Mac's loopback while an emulator is reached through `adb forward` — one
  // number for both meant a worktree that had run iOS could not then run
  // Android ("cannot bind listener: Address already in use"), which in a
  // scenario harness is a dead run rather than a message anyone reads.
  puppetAndroid: 9480,
  // The localdev updater server (scripts/release-build.mjs build --serve / e2e).
  // Slot 0 keeps the 8787 the committed localdev overlay names; release-build
  // patches only that endpoint's port to this one for a localdev build.
  updaterLocaldev: 8787,
};

// The cross-platform sync harness is the one consumer that needs a RANGE, not a
// single port: it boots a fresh server per scenario (plus a delay proxy for
// some), so `base + slot` would hand scenario 2 the neighboring slot's port.
// Each worktree gets a disjoint BAND instead. 21000 + 50 * 100 keeps the whole
// span clear of PORT_BASES above and below Linux's default ephemeral range
// (32768+), so no random outbound connection can ever be squatting a band port.
export const XPLAT_SYNC_BAND = { base: 21000, stride: 100 };

// The loopback ports tests/lib/sync-test-server.test.mjs binds to exercise the
// port-ownership refusal. TWO constraints, and satisfying only one has already
// cost a red run:
//   1. clear of every band above, so a probe can never disturb a real sync
//      server, dev server or QA bridge;
//   2. slot-derived, so two worktrees running that file at the same moment do
//      not both bind one port.
// It was a lone `XPLAT_SYNC_BAND.base - 7` — constraint 1 only, and therefore
// the same 20993 in every checkout. Seven concurrent worktrees then turned the
// file that exists to PIN a port-ownership bug into a victim of one:
// "listen EADDRINUSE: address already in use 127.0.0.1:20993". Do not
// "simplify" this back to a constant.
// Sits immediately above the xplat span and is derived from it, so it follows
// automatically if that band ever grows. Four ports per slot: a delayed
// scenario needs the pair (proxy on `base`, server on `base + 1`), plus slack.
export const PROBE_BAND = {
  base: XPLAT_SYNC_BAND.base + SLOTS * XPLAT_SYNC_BAND.stride,
  stride: 4,
};

// The hosted test stack (futo-notes-server's bundle, scripts/lib/hosted-stack.mjs
// startHostedStack): an API, three storage regions, mock-oidc, Postgres and
// MinIO, all at once. Sits above the probe span, clear of everything above it
// and of the ephemeral range. Eight ports per slot:
//   +0 API, +1..+3 storage regions, +4 mock-oidc, +5 Postgres, +6 MinIO.
export const HOSTED_STACK_BAND = {
  base: PROBE_BAND.base + SLOTS * PROBE_BAND.stride,
  stride: 8,
};

export function slotOf(root) {
  // Windows spells one root two ways (`git rev-parse` gives C:/src/x, Node's paths C:\src\x):
  // hash one, or `just tauri-dev` and `just puppet` land on different slots.
  const canonical = /^[A-Za-z]:[\\/]/.test(root) ? path.win32.normalize(root) : root;
  const hex = createHash('md5').update(canonical).digest('hex').slice(0, 8);
  return parseInt(hex, 16) % SLOTS;
}

/**
 * The bundle identifier `just tauri-dev` gives this worktree's instance.
 *
 * The `.dev` suffix has to stay LAST. It IS the dev/prod split the license
 * crate reads off the bundle id (docs/rules.md M3, `Environment::for_bundle_id`),
 * and an id that merely CONTAINS `.dev` resolves to PRODUCTION — the
 * fail-closed direction there, but the wrong answer for a dev build. This was
 * `com.futo.notes.dev.wt<slot>`, so every worktree dev build verified against
 * the production key, and once the buy destination became environment-split it
 * would have sent a developer to production checkout. The slot is here for
 * uniqueness (D-Bus single-instance), so it goes in the middle.
 */
export function devBundleId(root) {
  return `com.futo.notes.wt${slotOf(root)}.dev`;
}

/**
 * The executable file name `just tauri-dev` gives this branch's instance.
 *
 * The macOS Dock names an unbundled process by its executable's file name —
 * not productName, the embedded Info.plist, or the LaunchServices display name
 * (each measured 2026-09-25) — so the debug binary re-executes itself from a
 * hard link with this name (apps/tauri/src-tauri/src/dev_app_name.rs). `/`
 * cannot appear in a file name, but Finder and the Dock show `:` as `/`, so the
 * branch still reads verbatim. scripts/qa-target.mjs enumerates by the prefix.
 */
export const DEV_APP_FILE_NAME_PREFIX = 'FUTO Notes (Dev) · ';

export function devAppFileName(branch) {
  return `${DEV_APP_FILE_NAME_PREFIX}${branch.replaceAll('/', ':')}`;
}

/**
 * The dev-app names among `names` that belong to none of `liveBranches`.
 *
 * The same name keys what that instance leaves behind: its hard link in
 * target/debug (swept by tauri-dev.mjs) and, since an unbundled process has no
 * bundle id, its WebKit and Caches folders in ~/Library (swept by `just wt gc`).
 */
export function staleDevAppNames(names, liveBranches) {
  const live = new Set(liveBranches.map(devAppFileName));
  return names.filter((name) => name.startsWith(DEV_APP_FILE_NAME_PREFIX) && !live.has(name));
}

/** The port band tests/cross-platform-sync.mjs may allocate from. */
export function xplatSyncBand(root) {
  const slot = slotOf(root ?? worktreeRoot());
  const base = XPLAT_SYNC_BAND.base + slot * XPLAT_SYNC_BAND.stride;
  return { slot, base, end: base + XPLAT_SYNC_BAND.stride - 1 };
}

/** The port band the sync-server port-ownership tests may bind directly. */
export function probeBand(root) {
  const slot = slotOf(root ?? worktreeRoot());
  const base = PROBE_BAND.base + slot * PROBE_BAND.stride;
  return { slot, base, end: base + PROBE_BAND.stride - 1 };
}

/** The ports a hosted test stack started by this worktree listens on. */
export function hostedStackPorts(root) {
  const slot = slotOf(root ?? worktreeRoot());
  const base = HOSTED_STACK_BAND.base + slot * HOSTED_STACK_BAND.stride;
  return {
    slot,
    api: base,
    storage: base + 1,
    oidc: base + 4,
    postgres: base + 5,
    minio: base + 6,
  };
}

export function portsFor(root) {
  const slot = slotOf(root);
  return Object.fromEntries(
    Object.entries(PORT_BASES).map(([name, base]) => [
      name,
      base + slot * (name === 'mcp' ? 100 : 1),
    ]),
  );
}

// From this file's path, not the cwd: shell callers run the CLI from anywhere,
// and a cwd-derived root yields a different slot without failing.
function worktreeRoot() {
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
}

export function webPort(root) {
  const override = process.env.FUTO_DEV_PORT;
  if (override) {
    const port = Number(override);
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      throw new Error(`FUTO_DEV_PORT must be an integer 1-65535, got '${override}'`);
    }
    return port;
  }
  return PORT_BASES.web + slotOf(root ?? worktreeRoot());
}

export const ENV_NAMES = {
  tauriVite: 'VITE_PORT',
  web: 'WEB_VITE_PORT',
  sync: 'SYNC_PORT',
  syncIntegration: 'SYNC_INTEGRATION_PORT',
  syncIntegrationHosted: 'SYNC_INTEGRATION_HOSTED_PORT',
  mcp: 'FUTO_MCP_BASE_PORT',
  coinTuner: 'COIN_TUNER_PORT',
  crashlog: 'CRASHLOG_PORT',
  puppet: 'FUTO_PUPPET_PORT',
  puppetAndroid: 'FUTO_PUPPET_ANDROID_PORT',
  updaterLocaldev: 'UPDATER_LOCALDEV_PORT',
};

export function envLines(root) {
  const ports = portsFor(root);
  return [
    `export SLOT=${slotOf(root)}`,
    ...Object.entries(ENV_NAMES).map(([key, name]) => `export ${name}=${ports[key]}`),
  ].join('\n');
}

// CLI for shell callers, which must not hash inline: stock macOS has no md5sum.
if (import.meta.main) {
  const root = worktreeRoot();
  const ports = portsFor(root);
  const what = process.argv[2] || 'json';
  if (what === 'slot') console.log(slotOf(root));
  else if (what === 'env') console.log(envLines(root));
  else if (what === 'json')
    console.log(JSON.stringify({ root, slot: slotOf(root), ports }, null, 2));
  else if (what in ports) console.log(ports[what]);
  else {
    console.error(
      `unknown selector '${what}' — use slot, json, env, or one of: ${Object.keys(ports).join(', ')}`,
    );
    process.exit(1);
  }
}
