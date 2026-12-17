/**
 * The shared harness for tests/android-storage-migration.mjs: the app and its
 * vault paths, reading vault state off the device, the flows the stories reuse,
 * and `check`, which runs one story and records its result.
 */

import { createAndroidDevice } from '../lib/android/device.mjs';
import { parseDirListing } from '../lib/android/adbClient.mjs';
import { describeVaultViolations, vaultInvariant } from '../lib/vaultInvariant.mjs';

export const PACKAGE = 'com.futo.notes.dev';
// The debug build's dev/prod split (docs/rules.md M3): "FUTO Notes Dev", not "FUTO Notes".
export const DEVICE_VAULT = '/sdcard/Documents/FUTO Notes Dev';
export const APP_VAULT = `/sdcard/Android/data/${PACKAGE}/files/futo-notes`;
/**
 * A Device folder the user chose, made by THIS run under a name no other run or user
 * folder has, and the only folder besides the dev default this suite ever deletes.
 * Inside nothing of production's (M3). A fixed public name would be a real folder
 * someone could have chosen for their notes.
 */
const RUN_ID = `${Date.now().toString(36)}-${process.pid}`;
export const CHOSEN_NAME = `FUTO Notes Dev Chosen ${RUN_ID}`;
export const CHOSEN_VAULT = `/sdcard/Documents/${CHOSEN_NAME}`;
/** The folder a story moves the chosen one to while the app runs: this run's, too. */
export const CHOSEN_AWAY_VAULT = `${CHOSEN_VAULT} away`;
/** An empty folder this run makes to switch to with a copy too big for the launch check to open. */
export const CHOSEN_VAULT_TOO_WIDE = `${CHOSEN_VAULT} too wide`;
/** The mark a build writes in every Device folder it opens (docs/spec/app/vault-location.md). */
export const OWNER_MARKER = '.futo-notes-owner';
export const SEEDED_NOTE = 'Groceries.md';
export const SEEDED_BODY = '# Groceries\n- milk\n- eggs\n';
/** Diverges the two folders so the destination can't be adopted as a match. */
export const EDITED_BODY = '# Groceries\n- milk\n- eggs\n- bread\n';

// A migration copies + verifies + fsyncs the whole vault and then relaunches the
// process, so allow real work; the point is that it is BOUNDED.
const MIGRATION_TIMEOUT_MS = 90_000;

export const device = createAndroidDevice({ pkg: PACKAGE });
export const { adb } = device;

// ── Vault state ─────────────────────────────────────────────────

/** The two facts every migration assertion needs, in one adb round-trip. */
export function vaultContents(path) {
  const [listing, note] = adb.shellBatch([
    adb.listDirCommand(path),
    adb.readFileCommand(`${path}/${SEEDED_NOTE}`),
  ]);
  return { entries: parseDirListing(listing), note };
}

/** Platform-blind relative paths across both roots, for the shared end-of-story oracle. */
function vaultSnapshot() {
  return [
    ...vaultContents(APP_VAULT).entries.map((entry) => `app/${entry}`),
    ...vaultContents(DEVICE_VAULT).entries.map((entry) => `device/${entry}`),
    ...vaultContents(CHOSEN_VAULT).entries.map((entry) => `chosen/${entry}`),
  ].sort();
}

/** The migration's own success criteria: both notes present at the destination,
 *  the seeded one byte-for-byte, and the app running on that mode. */
export async function waitForVaultAt(path, mode) {
  await device.waitFor(
    `the vault to arrive at ${path} in ${mode} mode`,
    async () => {
      const { entries } = vaultContents(path);
      if (!entries.includes('Welcome.md') || !entries.includes(SEEDED_NOTE)) return false;
      return (await device.state()).storageMode === mode;
    },
    {
      timeoutMs: MIGRATION_TIMEOUT_MS,
      describeFailure: () =>
        `${path} holds: ${vaultContents(path).entries.join(', ') || '(nothing)'}`,
    },
  );
  const { note } = vaultContents(path);
  if (note !== SEEDED_BODY) {
    throw new Error(`migrated note content differs at ${path}: ${JSON.stringify(note)}`);
  }
}

/** The switch finished and left a usable app — not the blocking overlay. */
export async function waitForNoteListOn(mode) {
  const state = await device.waitForState(
    `the note list on the ${mode} vault`,
    (snapshot) => snapshot.storageMode === mode && snapshot.shellVisible,
    { timeoutMs: MIGRATION_TIMEOUT_MS },
  );
  if (state.movingNotes) throw new Error('still stuck on the migration overlay');
}

// ── Flows ───────────────────────────────────────────────────────

/** Reset to a first-run install with All-files access already granted, so the
 *  Device-storage leg never needs the system permission screen. */
export function resetInstall() {
  adb.clearData();
  adb.shell(`appops set --uid ${PACKAGE} MANAGE_EXTERNAL_STORAGE allow`);
  clearDevDefaultVault();
  // This run's own folder: nothing else carries its name, so nothing else is removed.
  removeRunFolders();
}

/**
 * The dev build's own default folder, which the stories start from empty. It carries the
 * dev identifier's mark or none; a production mark means it is not ours to clear.
 */
function clearDevDefaultVault() {
  const mark = adb.shell(adb.readFileCommand(`${DEVICE_VAULT}/${OWNER_MARKER}`), {
    allowFailure: true,
  });
  const owner = mark
    .split('\n')
    .map((line) => line.trim())
    .find(Boolean);
  if (owner && !owner.endsWith('.dev')) {
    throw new Error(`${DEVICE_VAULT} is marked for ${owner}: not a dev folder, not clearing it`);
  }
  adb.removeDir(DEVICE_VAULT);
}

/** Delete only the folders this run created (their names carry [RUN_ID]). */
function removeRunFolders() {
  for (const folder of [CHOSEN_VAULT, CHOSEN_AWAY_VAULT, CHOSEN_VAULT_TOO_WIDE]) {
    if (!folder.includes(RUN_ID)) throw new Error(`refusing to delete ${folder}: not this run's`);
    adb.removeDir(folder);
  }
}

/** End of the run: take this run's own folders off the device. */
export function cleanupRun() {
  removeRunFolders();
}

/** The first-run picker itself is under test here, so this taps through it. */
export async function completeFirstRunOnAppStorage() {
  device.launch();
  await device.waitForLabel('Where should your notes live?');
  await device.tap('App storage');
  await device.tap('Continue');
  // Rust seeds the welcome note during bootstrap; that is the vault existing.
  await device.waitFor('the seeded vault', () =>
    vaultContents(APP_VAULT).entries.includes('Welcome.md'),
  );
}

/** Represent a saved sign-in without contacting the hosted service. */
export async function seedHostedCredential() {
  const { vaultPath } = await device.waitUntilReady();
  const entry = `<string name="storage_refresh_token_ct|https://storage-test.invalid|${vaultPath}">fixture</string>`;
  const preferences = 'shared_prefs/futo_prefs.xml';
  const readPreferences = () => adb.shell(`run-as ${PACKAGE} cat ${preferences}`);
  adb.forceStop();
  const original = readPreferences();
  if (!original.includes('</map>')) throw new Error('could not seed the hosted credential');
  adb.shell(`run-as ${PACKAGE} sh -c 'cat > ${preferences}'`, {
    input: original.replace('</map>', `  ${entry}\n</map>`),
  });
  device.launch();
  return () => readPreferences().includes(entry);
}

/** A second note so a migration moves real user content, not just the seed. */
export function seedSecondNote(path) {
  adb.writeFile(`${path}/${SEEDED_NOTE}`, SEEDED_BODY);
  if (!vaultContents(path).entries.includes(SEEDED_NOTE)) {
    throw new Error(`failed to seed ${SEEDED_NOTE} in ${path}`);
  }
}

/**
 * Ask for the switch the way Settings does. Waiting for the app to be listening
 * first matters: this hook must be sent exactly once — the previous story ended in
 * a process restart, and a re-sent switch could run twice.
 */
export async function switchStorageTo(mode, folder) {
  await device.waitUntilReady();
  await device.callHook('storage-mode', folder ? { mode, folder } : { mode });
}

/** The app open on [folder] (paths compared by their end: /sdcard is a link). */
export async function waitForVaultFolder(folder) {
  const name = folder.split('/').pop();
  await device.waitForState(
    `the note list on ${folder}`,
    (snapshot) => snapshot.vaultPath?.endsWith(`/${name}`) && snapshot.shellVisible,
    { timeoutMs: MIGRATION_TIMEOUT_MS },
  );
}

/** Accept a switch's confirmation (a copy, or opening a folder as it is) once it is actually up. */
export async function confirmStorageSwitch() {
  await device.waitForState(
    'the switch to await confirmation',
    (snapshot) => snapshot.awaitingStorageConfirmation,
  );
  await device.callHook('confirm-storage');
}

/** Settings → Storage location → <label> → Continue, through the real UI.
 *  Settings is the note list's top-bar gear (the drawer it used to live in is
 *  gone — the list is a folder browser now). */
export async function tapThroughStoragePicker(label) {
  await device.tap('Settings', { scroll: false });
  await device.tap('Storage location');
  await device.waitForLabel('Where should your notes live?');
  await device.tap(label);
  await device.tap('Continue');
}

// ── Checks ──────────────────────────────────────────────────────

export const results = [];

export async function check(name, fn, { expectedCreations = [] } = {}) {
  const start = Date.now();
  const before = vaultSnapshot();
  try {
    await fn();
    const violations = vaultInvariant(before, vaultSnapshot(), expectedCreations);
    if (violations.length > 0) throw new Error(describeVaultViolations(violations));
    results.push({ name, pass: true });
    console.log(`  ✓ ${name} (${Date.now() - start}ms)`);
  } catch (error) {
    results.push({ name, pass: false, error: error.message });
    console.log(`  ✗ ${name} (${Date.now() - start}ms) — ${error.message}`);
  }
}
