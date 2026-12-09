/**
 * Shared setup and polling for the hosted-sync (Log in with FUTO) scenarios.
 */

import { sleep } from '../lib/mcp-client.mjs';
import { assert } from './waits-and-assertions.mjs';

// ── Hosted sync (Log in with FUTO) ──────────────────────────────
//
// These drive the REAL desktop app through the whole hosted flow against
// futo-notes-server's hosted test stack: sign in through mock-oidc, choose a
// region, pay through the mock web checkout, create the vault and confirm its
// recovery key saved (or unlock it by recovery key), and reach a first sync. Each scenario is one account: the runner hands it a
// `server` whose `sub` no other scenario signs in as.
//
// Two things stand in for hardware that a test process does not have, and
// neither hides a step:
//   - the BROWSER is this process (tests/lib/hosted-stack-browser.mjs). The app
//     publishes the URL it would have opened and waits; the driver follows it
//     as `sub`, ending at the app's own loopback listener, and the app's own
//     wait completes.
//   - the CAMERA is a string. `showPairingCode` hands the payload up as text and
//     the other instance is given that text, which is exactly what a scanner
//     would have produced — the relay round trip is otherwise real.
//
// They need two things that CI does not have yet: the hosted test stack (see
// hostedStackSource() and the skip in main()), and an OS secret store, because
// the desktop keeps its hosted secrets in the keyring and nowhere else.

/** The address the account card shows for this scenario's test user. */
export function hostedEmail(server) {
  return `${server.sub}@example.test`;
}

/**
 * Runs the wizard on [client] as this scenario's account. A new vault's
 * recovery key is confirmed saved on the way (the save screen's tick and
 * Continue); a vault that exists is unlocked with `options.recoveryKey`.
 * `authTime` backdates the sign-in, for a scenario whose account deletion must
 * ask to sign in again.
 */
export function hostedConnect(client, server, options = {}, { authTime } = {}) {
  return client.connectHosted({ serverUrl: server.url, ...options }, { sub: server.sub, authTime });
}

/** The recovery key [client]'s save screen last showed. */
export async function hostedRecoveryKey(client) {
  const key = (await client.hostedProgress()).recoveryKey;
  assertRecoveryKeyShape(key, client.name);
  return key;
}

/**
 * Fourteen groups of four: 52 Crockford base32 data characters and four check
 * characters from the same alphabet (the layout is documented in
 * `recovery_key.rs`).
 *
 * Crockford's alphabet leaves out I, L, O and U so a handwritten key cannot be
 * misread. A key that came back unformatted, or empty, is one a person cannot
 * write down or type back.
 *
 * Asserted as a shape rather than a value: the key is 256 bits of entropy and
 * differs every run.
 */
const CROCKFORD = '[0-9A-HJKMNP-TV-Z]';
const RECOVERY_KEY_SHAPE = new RegExp(`^(${CROCKFORD}{4}-){13}${CROCKFORD}{4}$`);

export function assertRecoveryKeyShape(key, who) {
  assert(typeof key === 'string', `${who}: no recovery key was produced`);
  assert(
    RECOVERY_KEY_SHAPE.test(key),
    `${who}: recovery key is not 56 Crockford characters in fourteen groups of four: ` +
      JSON.stringify(key),
  );
}

/** Polls until a note's content arrives on [client], syncing each time. */
export async function waitForSyncedNote(client, id, expected, timeoutMs = 60_000) {
  const start = Date.now();
  let last = null;
  while (Date.now() - start < timeoutMs) {
    last = await client.readNote(id).catch(() => null);
    if (last === expected) return;
    await client.syncNow().catch(() => {});
    await sleep(500);
  }
  throw new Error(
    `${client.name}: ${id} never arrived (last: ${JSON.stringify(last)}, wanted ${JSON.stringify(expected)})`,
  );
}

/**
 * How a manual sync was refused, by HTTP status rather than by sentence.
 *
 * A 402 or a 403 comes back inside the cycle's `failures` — the cycle itself
 * reports success — so "did it throw" is not the question. The status code is a
 * protocol fact and safe to assert on; the message is UI copy and is not (M15).
 */
export async function syncRefusal(client) {
  try {
    const result = await client.syncNow();
    const failures = result?.summary?.failures ?? [];
    return {
      refused: failures.length > 0,
      statuses: failures.map((failure) => failure.statusCode),
      // The engine's own reading of those statuses, which is what every shell
      // renders a banner from (futo_notes_sync::WriteRefusal).
      writeRefusal: result?.summary?.writeRefusal ?? null,
      detail: JSON.stringify(failures),
    };
  } catch (error) {
    return { refused: true, statuses: [], writeRefusal: null, detail: error.message };
  }
}

/**
 * Fails if [id] ever reaches [client]. Proof that a refused write stayed put.
 *
 * Asks whether the file exists rather than reading it: the local store answers
 * a missing note with an empty string, so a `readNote(...) === null` check here
 * never fires and would have passed whatever the server did.
 */
export async function assertNeverArrives(client, id, forMs = 4_000) {
  const start = Date.now();
  while (Date.now() - start < forMs) {
    await client.syncNow().catch(() => {});
    const arrived = await client.noteExists(id).catch(() => false);
    assert(!arrived, `${client.name}: ${id} arrived, but the write should have been refused`);
    await sleep(500);
  }
}
