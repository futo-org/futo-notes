import { describe, expect, it } from 'vitest';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
  ENV_NAMES,
  PORT_BASES,
  devAppFileName,
  staleDevAppNames,
  devBundleId,
  HOSTED_STACK_BAND,
  PROBE_BAND,
  hostedStackPorts,
  XPLAT_SYNC_BAND,
  envLines,
  probeBand,
  portsFor,
  slotOf,
  webPort,
  xplatSyncBand,
} from './slot.mjs';

const CLI = fileURLToPath(new URL('./slot.mjs', import.meta.url));
const runCli = (...args) => execFileSync('node', [CLI, ...args], { encoding: 'utf8' }).trim();

// Deliberate second implementation: a slot addresses already-claimed devices
// and running servers, so the value must never change.
function legacySlot(root) {
  return parseInt(createHash('md5').update(root).digest('hex').slice(0, 8), 16) % 50;
}

const ROOTS = [
  '/Users/mason/futo-notes',
  '/Users/mason/futo-notes/.claude/worktrees/mcp-perf-testing-issues-6e0198',
  '/home/mason/futo-notes',
  '/tmp/wt',
];

describe('slotOf', () => {
  it('matches the algorithm every previous copy used', () => {
    for (const root of ROOTS) {
      expect(slotOf(root)).toBe(legacySlot(root));
    }
  });

  it('is in range for every root', () => {
    for (const root of ROOTS) {
      expect(slotOf(root)).toBeGreaterThanOrEqual(0);
      expect(slotOf(root)).toBeLessThan(50);
    }
  });

  it('pins known roots to fixed slots', () => {
    expect(slotOf('/Users/mason/futo-notes')).toBe(13);
    expect(slotOf('/tmp/wt')).toBe(27);
    expect(slotOf('/')).toBe(2);
  });

  it('gives a Windows root one slot whichever slash spells it', () => {
    expect(slotOf('C:/src/futo-notes')).toBe(slotOf('C:\\src\\futo-notes'));
    expect(slotOf('C:\\src\\futo-notes')).toBe(legacySlot('C:\\src\\futo-notes'));
  });
});

describe('portsFor', () => {
  it('offsets every base by the slot', () => {
    const root = ROOTS[0];
    const slot = slotOf(root);
    expect(portsFor(root)).toEqual({
      tauriVite: PORT_BASES.tauriVite + slot,
      web: PORT_BASES.web + slot,
      sync: PORT_BASES.sync + slot,
      syncIntegration: PORT_BASES.syncIntegration + slot,
      syncIntegrationHosted: PORT_BASES.syncIntegrationHosted + slot,
      mcp: PORT_BASES.mcp + slot * 100,
      coinTuner: PORT_BASES.coinTuner + slot,
      crashlog: PORT_BASES.crashlog + slot,
      puppet: PORT_BASES.puppet + slot,
      puppetAndroid: PORT_BASES.puppetAndroid + slot,
      updaterLocaldev: PORT_BASES.updaterLocaldev + slot,
    });
  });

  // /verify's SKILL.md publishes these ranges, so the literals are the contract.
  it('pins the published port bases', () => {
    expect(PORT_BASES).toEqual({
      tauriVite: 5200,
      web: 5250,
      sync: 3100,
      syncIntegration: 3150,
      syncIntegrationHosted: 3200,
      mcp: 9223,
      coinTuner: 5300,
      crashlog: 5100,
      puppet: 9430,
      puppetAndroid: 9480,
      updaterLocaldev: 8787,
    });
  });

  it('isolates local crash collectors across worktree slots', () => {
    expect(slotOf(ROOTS[0])).not.toBe(slotOf(ROOTS[1]));
    expect(portsFor(ROOTS[0]).crashlog).toBe(5113);
    expect(portsFor(ROOTS[0]).crashlog).not.toBe(portsFor(ROOTS[1]).crashlog);
    const otherPorts = Object.entries(PORT_BASES)
      .filter(([name]) => name !== 'crashlog')
      .flatMap(([name, base]) =>
        Array.from({ length: 50 }, (_, slot) => base + slot * (name === 'mcp' ? 100 : 1)),
      );
    for (let port = 5100; port <= 5149; port++) expect(otherPorts).not.toContain(port);
  });

  it('keeps the tauri-dev and web ranges disjoint so both can run at once', () => {
    const slots = Array.from({ length: 50 }, (_, i) => i);
    const tauri = slots.map((s) => PORT_BASES.tauriVite + s);
    const web = slots.map((s) => PORT_BASES.web + s);
    expect(tauri.filter((p) => web.includes(p))).toEqual([]);
    expect(Math.max(...tauri)).toBe(5249);
    expect(Math.max(...web)).toBe(5299);
  });

  it('gives different worktrees different ports', () => {
    const a = portsFor(ROOTS[0]).web;
    const b = portsFor(ROOTS[1]).web;
    expect(a).not.toBe(b);
  });
});

// A band, not a single port: the cross-platform sync harness allocates one
// server (plus a delay proxy) per scenario. It used to start every worktree at a
// hardcoded 4000, which is how two runs came to share one server and database.
describe('xplatSyncBand', () => {
  const ALL = Array.from({ length: 50 }, (_, slot) => ({
    base: XPLAT_SYNC_BAND.base + slot * XPLAT_SYNC_BAND.stride,
    end: XPLAT_SYNC_BAND.base + slot * XPLAT_SYNC_BAND.stride + XPLAT_SYNC_BAND.stride - 1,
  }));

  it('derives the band from the slot', () => {
    for (const root of ROOTS) {
      const slot = slotOf(root);
      expect(xplatSyncBand(root)).toEqual({ slot, ...ALL[slot] });
    }
  });

  it('gives two worktrees disjoint bands', () => {
    const a = xplatSyncBand(ROOTS[0]);
    const b = xplatSyncBand(ROOTS[1]);
    expect(a.base).not.toBe(b.base);
    expect(a.end < b.base || b.end < a.base).toBe(true);
  });

  it('fits every scenario twice over, so a run cannot walk into the next band', () => {
    // Two ports per scenario (server + delay proxy) against ~20 scenarios.
    expect(XPLAT_SYNC_BAND.stride / 2).toBeGreaterThanOrEqual(40);
  });

  it('stays out of the ephemeral range, where an outbound connection could squat it', () => {
    // Linux's default ephemeral range starts at 32768, macOS's at 49152.
    expect(Math.max(...ALL.map((b) => b.end))).toBeLessThan(32768);
    expect(Math.min(...ALL.map((b) => b.base))).toBeGreaterThan(1024);
  });

  it('never overlaps a PORT_BASES range', () => {
    const singles = Object.values(PORT_BASES).flatMap((base) =>
      Array.from({ length: 50 }, (_, slot) => base + slot),
    );
    expect(singles.filter((port) => ALL.some((b) => port >= b.base && port <= b.end))).toEqual([]);
  });
});

// tests/lib/sync-test-server.test.mjs binds these ports for real. The probe used
// to be one hardcoded 20993 in every checkout — outside the real bands, but
// identical across worktrees — so seven concurrent `just test-unit` runs
// made that file reproduce the very port-ownership bug it exists to pin
// ("listen EADDRINUSE: address already in use 127.0.0.1:20993"). Both halves are
// asserted here so a "simplification" back to a constant fails red.
describe('hostedStackPorts', () => {
  const band = (slot) => ({
    base: HOSTED_STACK_BAND.base + slot * HOSTED_STACK_BAND.stride,
    end: HOSTED_STACK_BAND.base + (slot + 1) * HOSTED_STACK_BAND.stride - 1,
  });

  it('puts every service of one stack inside its own band', () => {
    for (const root of ROOTS) {
      const ports = hostedStackPorts(root);
      const { base, end } = band(slotOf(root));
      // The three storage regions take storage, storage + 1 and storage + 2.
      for (const port of [
        ports.api,
        ports.storage,
        ports.storage + 2,
        ports.oidc,
        ports.postgres,
        ports.minio,
      ]) {
        expect(port >= base && port <= end, `${port} in ${base}-${end}`).toBe(true);
      }
      expect(
        new Set([
          ports.api,
          ports.storage,
          ports.storage + 1,
          ports.storage + 2,
          ports.oidc,
          ports.postgres,
          ports.minio,
        ]).size,
      ).toBe(7);
    }
  });

  it('sits above the probe span and below the ephemeral range', () => {
    expect(HOSTED_STACK_BAND.base).toBe(PROBE_BAND.base + 50 * PROBE_BAND.stride);
    expect(band(49).end).toBeLessThan(32768);
  });

  it('never overlaps a PORT_BASES range', () => {
    const singles = Object.values(PORT_BASES).flatMap((base) =>
      Array.from({ length: 50 }, (_, slot) => base + slot),
    );
    const all = Array.from({ length: 50 }, (_, slot) => band(slot));
    expect(singles.filter((port) => all.some((b) => port >= b.base && port <= b.end))).toEqual([]);
  });
});

describe('probeBand', () => {
  const ALL = Array.from({ length: 50 }, (_, slot) => ({
    base: PROBE_BAND.base + slot * PROBE_BAND.stride,
    end: PROBE_BAND.base + slot * PROBE_BAND.stride + PROBE_BAND.stride - 1,
  }));

  it('derives the band from the slot', () => {
    for (const root of ROOTS) {
      const slot = slotOf(root);
      expect(probeBand(root)).toEqual({ slot, ...ALL[slot] });
    }
  });

  it('gives two worktrees disjoint probe ports', () => {
    const a = probeBand(ROOTS[0]);
    const b = probeBand(ROOTS[1]);
    expect(a.base).not.toBe(b.base);
    expect(a.end < b.base || b.end < a.base).toBe(true);
  });

  it('fits the pair a delayed scenario needs (proxy on base, server on base+1)', () => {
    expect(PROBE_BAND.stride).toBeGreaterThanOrEqual(2);
  });

  it('never overlaps the cross-platform sync bands', () => {
    const xplat = Array.from({ length: 50 }, (_, slot) => ({
      base: XPLAT_SYNC_BAND.base + slot * XPLAT_SYNC_BAND.stride,
      end: XPLAT_SYNC_BAND.base + slot * XPLAT_SYNC_BAND.stride + XPLAT_SYNC_BAND.stride - 1,
    }));
    for (const probe of ALL) {
      expect(xplat.some((b) => probe.base <= b.end && probe.end >= b.base)).toBe(false);
    }
  });

  it('never overlaps a PORT_BASES range', () => {
    const singles = Object.values(PORT_BASES).flatMap((base) =>
      Array.from({ length: 50 }, (_, slot) => base + slot),
    );
    expect(singles.filter((port) => ALL.some((b) => port >= b.base && port <= b.end))).toEqual([]);
  });

  it('stays out of the ephemeral range, where an outbound connection could squat it', () => {
    expect(Math.max(...ALL.map((b) => b.end))).toBeLessThan(32768);
    expect(Math.min(...ALL.map((b) => b.base))).toBeGreaterThan(1024);
  });
});

// The justfile and skills call these strings; renaming one breaks them with
// nothing else red.
describe('CLI selectors', () => {
  it('exposes shell exports through the ports recipe', () => {
    const root = JSON.parse(runCli('json')).root;
    expect(execFileSync('just', ['ports', 'env'], { cwd: root, encoding: 'utf8' }).trim()).toBe(
      envLines(root),
    );
  });
  it('prints the slot of the repo it runs in', () => {
    const { root } = JSON.parse(runCli('json'));
    expect(runCli('slot')).toBe(String(slotOf(root)));
  });

  it('exposes one selector per port, each matching portsFor', () => {
    const root = JSON.parse(runCli('json')).root;
    for (const name of Object.keys(PORT_BASES)) {
      expect(Number(runCli(name))).toBe(portsFor(root)[name]);
    }
  });

  it('defaults to json carrying root, slot and every port', () => {
    const out = JSON.parse(runCli());
    expect(Object.keys(out.ports).sort()).toEqual(Object.keys(PORT_BASES).sort());
    expect(out.slot).toBe(slotOf(out.root));
  });

  it('emits eval-able exports for every port', () => {
    const root = JSON.parse(runCli('json')).root;
    const lines = runCli('env').split('\n');
    expect(lines).toContain(`export SLOT=${slotOf(root)}`);
    for (const [key, envName] of Object.entries(ENV_NAMES)) {
      expect(lines).toContain(`export ${envName}=${portsFor(root)[key]}`);
    }
    expect(envLines(root)).toBe(runCli('env'));
  });

  it('every port has a shell name, so `env` can never silently drop one', () => {
    expect(Object.keys(ENV_NAMES).sort()).toEqual(Object.keys(PORT_BASES).sort());
  });

  it('pins the published shell variable names', () => {
    expect(ENV_NAMES).toEqual({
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
    });
  });

  it('fails loudly on an unknown selector', () => {
    expect(() => runCli('nope')).toThrow();
  });
});

describe('webPort', () => {
  it('derives from the slot by default', () => {
    delete process.env.FUTO_DEV_PORT;
    expect(webPort(ROOTS[0])).toBe(PORT_BASES.web + slotOf(ROOTS[0]));
  });

  it('gives the same port from an unrelated cwd', () => {
    delete process.env.FUTO_DEV_PORT;
    const fromRoot = execFileSync(
      'node',
      [
        '-e',
        `import(${JSON.stringify(pathToFileURL(CLI).href)}).then((m) => console.log(m.webPort()))`,
      ],
      { cwd: '/', encoding: 'utf8' },
    ).trim();
    expect(Number(fromRoot)).toBe(Number(runCli('web')));
  });

  it('honors FUTO_DEV_PORT so a one-off run can pin the port', () => {
    process.env.FUTO_DEV_PORT = '5173';
    try {
      expect(webPort(ROOTS[0])).toBe(5173);
    } finally {
      delete process.env.FUTO_DEV_PORT;
    }
  });

  // Must fail here, not reach vite as `port: NaN` under strictPort.
  it.each(['foo', '', '0', '70000', '5173.5'])('rejects FUTO_DEV_PORT=%o', (value) => {
    process.env.FUTO_DEV_PORT = value;
    try {
      if (value === '') {
        expect(webPort(ROOTS[0])).toBe(PORT_BASES.web + slotOf(ROOTS[0]));
      } else {
        expect(() => webPort(ROOTS[0])).toThrow(/FUTO_DEV_PORT/);
      }
    } finally {
      delete process.env.FUTO_DEV_PORT;
    }
  });
});

// The MCP/QA bridge base used to be a fixed 9223 for every checkout, so two
// worktrees fought over one port and an unrelated loopback listener could alias
// it (pc_50660eca8873, pc_4742535db909, pc_7fac6f19cc66, pc_c63c48f0128c,
// pc_8928c073b738). It is slot-derived now; the plugin scans 100 ports up from
// the base, so the whole span must stay clear of the next service's range.
describe('mcp bridge base port', () => {
  it('gives every slot a base disjoint from every other service base', () => {
    const slots = Array.from({ length: 50 }, (_, i) => i);
    const mcp = slots.map((s) => PORT_BASES.mcp + s * 100);
    expect(Math.min(...mcp)).toBe(9223);
    expect(Math.max(...mcp)).toBe(14123);
    expect(mcp.every((base, i) => base + 99 < (mcp[i + 1] ?? Infinity))).toBe(true);
    for (const other of [
      'tauriVite',
      'web',
      'sync',
      'syncIntegration',
      'syncIntegrationHosted',
      'coinTuner',
    ]) {
      const theirs = slots.map((s) => PORT_BASES[other] + s);
      expect(theirs.every((port) => mcp.every((base) => port < base || port > base + 99))).toBe(
        true,
      );
    }
    expect(mcp.at(-1) + 99).toBeLessThan(XPLAT_SYNC_BAND.base);
  });

  it('gives two different worktrees different bases', () => {
    expect(portsFor(ROOTS[0]).mcp).not.toBe(portsFor(ROOTS[1]).mcp);
  });
});

// The regression this exists for: the identifier was `com.futo.notes.dev.wt<slot>`,
// which ends in the slot, not in `.dev`. `Environment::for_bundle_id` matches the
// SUFFIX, so every worktree dev build resolved to Production — it verified against
// the production key and would have opened production checkout from Buy. Caught
// 2026-09-10 while proving the environment-split buy destination on a dev build.
describe('worktree dev bundle id', () => {
  it('ends in .dev, which is what makes it a dev build (M3)', () => {
    for (const root of ROOTS) {
      expect(devBundleId(root).endsWith('.dev')).toBe(true);
    }
  });

  it('is neither of the two shipping ids', () => {
    for (const root of ROOTS) {
      expect(devBundleId(root)).not.toBe('com.futo.notes');
      expect(devBundleId(root)).not.toBe('com.futo.notes.dev');
    }
  });

  it('gives two different worktrees different ids', () => {
    expect(devBundleId(ROOTS[0])).not.toBe(devBundleId(ROOTS[1]));
  });
});

describe('dev app file name', () => {
  it('keeps the branch verbatim, writing `/` as the `:` macOS displays as `/`', () => {
    expect(devAppFileName('claude/dev-app-names')).toBe('FUTO Notes (Dev) · claude:dev-app-names');
  });

  it('is stale once no live branch owns it, and never names anything unprefixed', () => {
    const names = [
      'FUTO Notes (Dev) · claude:live',
      'FUTO Notes (Dev) · claude:gone',
      'futo-notes-tauri',
      'com.futo.notes',
    ];
    expect(staleDevAppNames(names, ['claude/live', 'main'])).toEqual([
      'FUTO Notes (Dev) · claude:gone',
    ]);
    expect(staleDevAppNames(names, [])).toEqual(names.slice(0, 2));
  });
});
