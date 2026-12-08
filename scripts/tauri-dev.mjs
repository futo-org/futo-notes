#!/usr/bin/env node
/**
 * Worktree-aware wrapper for `just tauri-dev`.
 *
 * When run from the main repo:
 *   - Points notes to ~/Documents/fake-notes (never touches ~/Documents/futo-notes)
 *   - Seeds fake-notes with test notes on first launch
 *
 * When run from a git worktree it automatically:
 *   - Assigns a unique Vite port (5200–5249) derived from the worktree path
 *   - Uses a unique app identifier to avoid D-Bus single-instance conflicts
 *   - Isolates app data to {worktree}/.tauri-data/ so the real vault is untouched
 *   - Seeds a small test vault on first launch
 *
 * Either way, the current git branch names the instance so parallel dev
 * instances are distinguishable: the window title and sidebar through
 * VITE_DEV_BRANCH, the macOS Dock and Cmd-Tab through FUTO_DEV_APP_FILE_NAME
 * (see devAppFileName). A detached HEAD keeps the plain dev names.
 *
 * Sync is not started here — `just qa-server` runs this worktree's own server.
 */
import { execSync, spawn } from 'child_process';
import {
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'fs';
import { homedir } from 'os';
import { join } from 'path';
import { devDataDirectory } from './lib/dev-instance-paths.mjs';
import { devAppFileName, devBundleId, portsFor, slotOf, staleDevAppNames } from './lib/slot.mjs';
import { claimTauriSlot } from './tauri/slot-lease.mjs';
import { releaseVaultRefusal } from './lib/release-vault.mjs';

/** Stop the launch when `notesDir` reaches the release vault, however the path gets there (a
 *  symlinked `fake-notes`, a folder inside or above it): a dev build must not touch the real
 *  notes (M3). Checked on the folder a launch settles on, before it is created. */
function refuseReleaseVault(notesDir) {
  const refusal = releaseVaultRefusal(notesDir);
  if (!refusal) return;
  console.error(`[tauri-dev] the notes folder ${refusal}; refusing.`);
  process.exit(1);
}

const repoRoot = execSync('git rev-parse --show-toplevel', { encoding: 'utf8' }).trim();
const releaseSlot = claimTauriSlot(repoRoot);
process.on('exit', releaseSlot);
let tauriChild;
function supervise(child) {
  tauriChild = child;
  child.once('error', (error) => {
    console.error(`[tauri-dev] failed to start cargo: ${error.message}`);
    process.exit(1);
  });
  child.once('exit', (code, signal) => {
    process.exit(signal ? 1 : (code ?? 1));
  });
}
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    if (tauriChild) tauriChild.kill(signal);
    else process.exit(1);
  });
}

// Worktrees have .git as a file; the main repo has it as a directory.
const isWorktree = statSync(join(repoRoot, '.git')).isFile();

const branch = execSync('git branch --show-current', { encoding: 'utf8' }).trim();
const BRANCH_ENV = branch
  ? { VITE_DEV_BRANCH: branch, FUTO_DEV_APP_FILE_NAME: devAppFileName(branch) }
  : {};

// The binary links itself under its branch's name on every launch; drop the
// links earlier branches left beside it so they stop pinning old binaries.
const cargoOutputDir = join(repoRoot, 'target', 'debug');
if (existsSync(cargoOutputDir)) {
  for (const name of staleDevAppNames(readdirSync(cargoOutputDir), branch ? [branch] : [])) {
    rmSync(join(cargoOutputDir, name));
  }
}

// The dev app runs under XWayland by default; packaged builds run native Wayland
// (platform_integration.rs). Dev stays here because on native Wayland one `just puppet`
// key chord reaches the page twice. WebKitGTK here is GTK3, which on Wayland only
// renders at whole-number scales: at a fractional display scale (1.6x) it draws at 2x and
// the compositor shrinks the window, softening every glyph edge. Under XWayland (KDE with
// "apply scaling themselves") it draws at the true scale. FUTO_DEV_WAYLAND=1 runs native
// Wayland instead.
const DISPLAY_BACKEND_ENV =
  process.platform !== 'linux'
    ? {}
    : process.env.FUTO_DEV_WAYLAND === '1'
      ? { WINIT_UNIX_BACKEND: 'wayland', GDK_BACKEND: 'wayland' }
      : { WINIT_UNIX_BACKEND: 'x11', GDK_BACKEND: 'x11' };

// Dev fake-update flag: `just tauri-dev --fake-update[=X.Y.Z]` (or FUTO_FAKE_UPDATE)
// makes the app show a synthetic "update available" so the banner + Settings can
// be iterated without a server or a signed build. Plumbed to the frontend as
// VITE_FAKE_UPDATE (read by the dev-only src/features/system/updater.fake backend).
const fakeArg = process.argv
  .slice(2)
  .find((a) => a === '--fake-update' || a.startsWith('--fake-update='));
// `--fake-update` or `--fake-update=` (empty) both enable with the default version.
const fakeUpdate = fakeArg
  ? fakeArg.split('=')[1] || '9.9.9'
  : process.env.FUTO_FAKE_UPDATE || null;
const FAKE_ENV = fakeUpdate ? { VITE_FAKE_UPDATE: fakeUpdate } : {};
if (fakeUpdate)
  console.log(
    `[tauri-dev] FAKE UPDATE on → app will show an update available (v${fakeUpdate}); install is simulated`,
  );

// `just tauri-dev --log`: the debug app writes .tauri-data/tauri-dev.log for `just desktop-logs`
// (dev_log_file.rs), its webview console included (installDevConsoleForwarding.ts). Without the
// flag the variable is cleared, so one exported in the shell does not turn the log on.
const DEV_LOG_ENV = { VITE_DEV_LOG: process.argv.slice(2).includes('--log') ? '1' : '' };

// The desktop editor's engine (src/features/editor/desktop/wasm/); Cargo makes a rebuild cheap.
execSync('node scripts/build-editor-wasm.mjs', { cwd: repoRoot, stdio: 'inherit' });

(async () => {
  if (!isWorktree) {
    // Main repo: point notes at ~/Documents/fake-notes so the real vault is untouched.
    const dataDir = devDataDirectory(repoRoot);
    const notesDir = join(homedir(), 'Documents', 'fake-notes');
    refuseReleaseVault(notesDir);

    mkdirSync(notesDir, { recursive: true });
    mkdirSync(dataDir, { recursive: true });
    writeFileSync(
      join(dataDir, 'notes-dir-override.json'),
      JSON.stringify({ notesDir }, null, 2) + '\n',
    );

    // Seed test notes if none exist yet.
    if (readdirSync(notesDir).filter((f) => f.endsWith('.md')).length === 0) {
      writeFileSync(
        join(notesDir, 'welcome.md'),
        '# Welcome\n\nThis is the dev notes vault. Your real vault is in `~/Documents/futo-notes`.\n',
      );
      writeFileSync(
        join(notesDir, 'test note.md'),
        '# Test Note\n\nA sample note for development testing.\n',
      );
      writeFileSync(
        join(notesDir, 'another note.md'),
        '# Another Note\n\nUseful for testing [[test note]] links and search.\n',
      );
    }

    console.log(`[tauri-dev] main repo | notes: ${notesDir}`);

    const child = spawn('cargo', ['tauri', 'dev', '--config', 'src-tauri/tauri.dev.conf.json'], {
      cwd: join(repoRoot, 'apps/tauri'),
      env: {
        ...process.env,
        ...DISPLAY_BACKEND_ENV,
        ...FAKE_ENV,
        ...DEV_LOG_ENV,
        ...BRANCH_ENV,
        FUTO_NOTES_DATA_DIR: dataDir,
        // Disjoint per-slot band for the debug MCP/QA bridge (see application.rs).
        FUTO_MCP_BASE_PORT: String(portsFor(repoRoot).mcp),
      },
      stdio: 'inherit',
    });
    supervise(child);
  } else {
    const slot = slotOf(repoRoot);
    const vitePort = portsFor(repoRoot).tauriVite;
    const identifier = devBundleId(repoRoot);
    const dataDir = devDataDirectory(repoRoot);
    const notesDir = join(dataDir, 'notes');

    // Install dependencies if missing (worktrees need their own node_modules).
    if (!existsSync(join(repoRoot, 'node_modules'))) {
      console.log('[tauri-dev] node_modules missing — running pnpm install…');
      execSync('pnpm install', { cwd: repoRoot, stdio: 'inherit' });
    }

    // Set up isolated notes dir.
    refuseReleaseVault(notesDir);
    mkdirSync(notesDir, { recursive: true });
    writeFileSync(
      join(dataDir, 'notes-dir-override.json'),
      JSON.stringify({ notesDir }, null, 2) + '\n',
    );

    // Seed test notes if none exist yet.
    if (readdirSync(notesDir).filter((f) => f.endsWith('.md')).length === 0) {
      writeFileSync(
        join(notesDir, 'welcome.md'),
        '# Welcome\n\nThis is a worktree dev instance of FUTO Notes.\n\nNotes here are isolated from your real vault.\n',
      );
      writeFileSync(
        join(notesDir, 'test note.md'),
        '# Test Note\n\nA sample note for testing. Try editing, linking, and syncing.\n',
      );
      writeFileSync(
        join(notesDir, 'another note.md'),
        '# Another Note\n\nUseful for testing [[test note]] links and search.\n',
      );
    }

    const configOverride = JSON.stringify({
      identifier,
      build: {
        beforeDevCommand: `pnpm --dir ../.. run dev --host 127.0.0.1 --port ${vitePort} --strictPort`,
        devUrl: `http://127.0.0.1:${vitePort}`,
      },
    });

    console.log(`[tauri-dev] worktree slot ${slot} | vite port ${vitePort} | id ${identifier}`);
    console.log(`[tauri-dev] data dir: ${dataDir}`);

    // Wait for server + write preferences BEFORE spawning Tauri.
    // Server is external — no sync setup needed for dev

    const tauri = spawn(
      'cargo',
      ['tauri', 'dev', '--config', 'src-tauri/tauri.dev.conf.json', '--config', configOverride],
      {
        cwd: join(repoRoot, 'apps/tauri'),
        env: {
          ...process.env,
          ...DISPLAY_BACKEND_ENV,
          ...FAKE_ENV,
          ...DEV_LOG_ENV,
          ...BRANCH_ENV,
          FUTO_NOTES_DATA_DIR: dataDir,
          FUTO_MCP_BASE_PORT: String(portsFor(repoRoot).mcp),
        },
        stdio: 'inherit',
      },
    );
    supervise(tauri);
  }
})().catch((err) => {
  console.error(err);
  process.exit(1);
});
