/**
 * Scenarios: the hosted recovery key — saved before anything else happens, and
 * replaced from the account card — against futo-notes-server's hosted test
 * stack. One account per scenario, as in `hosted-sync-scenarios.mjs`.
 */

import { restartDesktopTauriInstance } from '../lib/tauri-instance.mjs';
import { hostedConnect, hostedRecoveryKey, waitForSyncedNote } from './hosted-sync-helpers.mjs';
import { REPO_ROOT } from './run-state.mjs';
import { assert, assertEqual } from './waits-and-assertions.mjs';

/** What the save screen shows as the key, or null when it is not up. */
const SHOWN_KEY = `document.querySelector('.hosted-recovery-key')?.textContent.trim() ?? null`;

/**
 * A vault created and then quit on its save screen, before the key was
 * confirmed saved. The relaunched app opens that screen by itself with the
 * same key, Settings cannot be closed over it, and ticking the box and
 * Continue finish the wizard into a first sync.
 *
 * Nothing calls a hosted hook between the restart and the confirm: the screen
 * coming back is the app's own boot path, and the confirm is the screen's own
 * checkbox and button.
 */
export async function hostedUnsavedRecoveryKeyReturnsAfterARestart(a, _b, server) {
  const stopped = await hostedConnect(a, server, { stopAtStep: 'saveRecoveryKey' });
  assertEqual(stopped.step, 'saveRecoveryKey', 'a new vault stops on the save screen');
  const key = await hostedRecoveryKey(a);

  await restartDesktopTauriInstance(a, REPO_ROOT, { env: { FUTO_HOSTED_SERVER: server.url } });

  await a.waitForCondition(`(${SHOWN_KEY}) !== null`, 60_000, 'the save screen at launch');
  assertEqual(await a.readWebview(SHOWN_KEY), key, 'the relaunched save screen shows the same key');
  assertEqual(
    await a.readWebview(`document.querySelector('.settings-close')?.disabled ?? null`),
    true,
    'Settings cannot be closed over an unconfirmed recovery key',
  );
  assertEqual(
    await a.readWebview(
      `document.querySelector('.hosted-checkbox ~ .settings-actions button').disabled`,
    ),
    true,
    'Continue waits for the box to be ticked',
  );

  await a.readWebview(`(document.querySelector('.hosted-checkbox input').click(), true)`);
  await a.readWebview(
    `(document.querySelector('.hosted-checkbox ~ .settings-actions button').click(), true)`,
  );
  await a.waitForCondition(`(${SHOWN_KEY}) === null`, 30_000, 'the save screen to close');

  // The hook learns which server this relaunched process is on (for the
  // reset after the scenario); the vault is unlocked, so it only reads `ready`.
  const account = await hostedConnect(a, server);
  assertEqual(account.step, 'ready', 'confirming the key finishes the wizard');
  assertEqual((await a.hostedProgress()).recoveryKey, null, 'a confirmed key is never shown again');

  await a.writeNote('hosted after the save screen', '# Saved\nThe key is written down.');
  const summary = await a.syncNow();
  assertEqual(
    summary.summary.failures.length,
    0,
    `sync after the confirm reported failures: ${JSON.stringify(summary.summary.failures)}`,
  );
  await a.readWebview(`(document.querySelector('.settings-close')?.click(), true)`);
}

/**
 * The account card's New recovery key replaces the old one: a second device
 * typing the old key is refused, and the new key opens the vault.
 */
export async function hostedNewRecoveryKeyInvalidatesTheOldOne(a, b, server) {
  await hostedConnect(a, server);
  const oldKey = await hostedRecoveryKey(a);
  const noteId = 'hosted under a new key';
  const body = '# New key\nWritten before the key was replaced.';
  await a.writeNote(noteId, body);
  await a.syncNow();

  const newKey = await a.newRecoveryKey();
  assert(newKey !== oldKey, 'a new recovery key is a different key');
  assertEqual(await hostedRecoveryKey(a), newKey, 'the save screen showed the new key');

  let refusal = null;
  try {
    await hostedConnect(b, server, { recoveryKey: oldKey });
  } catch (error) {
    refusal = error.message;
  }
  assert(
    refusal?.includes('"kind":"wrongRecoveryKey"'),
    `the replaced key must not open the vault: ${refusal ?? 'it did'}`,
  );

  const account = await hostedConnect(b, server, { recoveryKey: newKey });
  assertEqual(account.step, 'ready', 'the new recovery key opens the vault');
  await waitForSyncedNote(b, noteId, body);
}
