/**
 * Scenarios: the hosted-sync flow against futo-notes-server's hosted test stack.
 *
 * Each scenario is one account: `server.sub` is a test user no other scenario
 * signs in as, and both clients of a scenario sign in as it.
 */

import { sleep } from '../lib/mcp-client.mjs';
import { lapseSubscription } from '../lib/hosted-stack-browser.mjs';
import { restartDesktopTauriInstance } from '../lib/tauri-instance.mjs';
import {
  assertNeverArrives,
  assertRecoveryKeyShape,
  hostedConnect,
  hostedEmail,
  syncRefusal,
  waitForSyncedNote,
} from './hosted-sync-helpers.mjs';
import { REPO_ROOT } from './run-state.mjs';
import { assert, assertEqual } from './waits-and-assertions.mjs';

/**
 * A brand-new account signs in, gets a region without being asked, subscribes,
 * chooses a vault password, is shown a recovery key once, and reaches a first
 * sync.
 */
export async function hostedNoVaultShapeReachesAFirstSync(a, _b, server) {
  const account = await hostedConnect(a, server);

  assertEqual(account.step, 'ready', 'the wizard should finish on the account card');
  assertEqual(account.email, hostedEmail(server), 'the account card names who is signed in');
  // Every stack region runs on this machine, so which one is fastest is not
  // predictable; that one was chosen at all is.
  assert(account.region, 'the account was given a region without being asked');
  assert(account.billing?.entitled === true, 'the account may write after checkout');
  assertEqual(account.banner, 'none', 'a paid-up account shows no banner');

  const progress = await a.hostedProgress();
  assertEqual(
    progress.opened.length,
    2,
    `a fresh account opens the browser twice — sign-in then checkout (opened ${progress.opened.length})`,
  );
  assert(
    new URL(progress.opened[0]).searchParams.get('redirect_uri')?.startsWith('http://127.0.0.1:'),
    `desktop signs in through a loopback redirect: ${progress.opened[0]}`,
  );
  assertRecoveryKeyShape(progress.recoveryKey, a.name);

  // The wizard exists to reach a sync, so the proof is a note on the server.
  const noteId = 'hosted first sync';
  const body = '# Hosted\nThe wizard finished and this went up.';
  await a.writeNote(noteId, body);
  const summary = await a.syncNow();
  assertEqual(
    summary.summary.failures.length,
    0,
    `the first hosted sync reported failures: ${JSON.stringify(summary.summary.failures)}`,
  );
  assert(
    summary.status.appState.lastSyncedAt !== null,
    'the first hosted sync never completed a cycle',
  );
  assertEqual(summary.status.appState.lastSyncError, '', 'the first hosted sync reported an error');
}

/**
 * A second device signs in, finds a vault already there, and unlocks it by
 * typing the vault password — no region, no subscribe step, no recovery key.
 */
export async function hostedVaultExistsUnlocksByVaultPassword(a, b, server) {
  await hostedConnect(a, server);
  const noteId = 'hosted by password';
  const body = '# By password\nTyped on the first device.';
  await a.writeNote(noteId, body);
  await a.syncNow();

  const account = await hostedConnect(b, server);
  assertEqual(account.step, 'ready', 'the second device should reach the account card');

  const progress = await b.hostedProgress();
  assertEqual(
    progress.opened.length,
    1,
    `a vault that exists skips subscribe — only sign-in opens a browser (opened ${JSON.stringify(progress.opened)})`,
  );
  assertEqual(
    progress.recoveryKey,
    null,
    'the recovery key is shown on a fresh vault only, never on an unlock',
  );

  await waitForSyncedNote(b, noteId, body);
}

/**
 * A device with nothing but the recovery key gets in — typed the way a person
 * retypes one, in lower case with the dashes left out.
 */
export async function hostedVaultExistsUnlocksByRecoveryKey(a, b, server) {
  await hostedConnect(a, server);
  const recoveryKey = (await a.hostedProgress()).recoveryKey;
  assertRecoveryKeyShape(recoveryKey, a.name);

  const noteId = 'hosted by recovery key';
  const body = '# By recovery key\nTyped on the first device.';
  await a.writeNote(noteId, body);
  await a.syncNow();

  const account = await hostedConnect(b, server, {
    door: 'recoveryKey',
    // No vault password at all: the door must not quietly fall back to one.
    vaultPassword: undefined,
    recoveryKey: recoveryKey.toLowerCase().replaceAll('-', ''),
  });
  assertEqual(account.step, 'ready', 'the recovery key should unlock the vault');

  await waitForSyncedNote(b, noteId, body);
}

/**
 * The device being set up shows a code, the unlocked one reads it and
 * confirms, and the key travels over the relay. The scanned string is passed
 * between the two instances in place of a camera.
 */
export async function hostedPairingBetweenTwoDesktopInstances(a, b, server) {
  await hostedConnect(a, server);
  const noteId = 'hosted by pairing';
  const body = '# By pairing\nTyped on the unlocked device.';
  await a.writeNote(noteId, body);
  await a.syncNow();

  // B signs in and stops at the unlock screen — signed in, still locked, which
  // is where a person stands while holding the code up to their phone.
  const locked = await hostedConnect(b, server, { stopAtStep: 'unlock' });
  assertEqual(locked.step, 'unlock', 'the second device should be signed in and locked');

  await b.startShowPairingCode();
  const payload = await b.waitForPairingPayload();
  assert(payload.includes('futo_notes_pairing'), `not a pairing payload: ${payload.slice(0, 120)}`);

  // The confirmation sheet's content, on the unlocked device. Nothing has been
  // sent at this point; acceptPairing reads the code and only then confirms.
  const shown = await a.acceptPairing(payload);
  assert(
    typeof shown.deviceName === 'string' && shown.deviceName.length > 0,
    'the confirmation sheet must name the device it is about to hand a key to',
  );
  assertEqual(shown.platform, 'desktop', 'a laptop pairing to a laptop reports desktop');

  const account = await b.awaitShowPairingCode();
  assertEqual(account.step, 'ready', 'the paired device should reach the account card');

  await waitForSyncedNote(b, noteId, body);
}

/**
 * A lapsed subscription pauses writes and says so the moment one is refused,
 * while the other device's notes keep arriving. Subscribing again lets the
 * held-back write go up and clears the banner on its own.
 */
export async function hostedLapsedSubscriptionPausesWritesAndKeepsReads(a, b, server) {
  await hostedConnect(a, server);
  await hostedConnect(b, server);

  const arriving = 'hosted lapsed arrival';
  const arrivingBody = '# Pushed before the lapse\nThis still has to reach the other device.';
  await a.writeNote(arriving, arrivingBody);
  await a.syncNow();

  await lapseSubscription(server.url, server.sub);

  // Lapsed but nothing refused yet: the account reads, and no banner says
  // anything before a write is refused (ADR 0014, decision 3).
  const before = await b.hostedAccount();
  assert(before.billing?.entitled === false, 'billing should report the account cannot write');
  assertEqual(before.banner, 'none', 'no banner before a write is refused');

  // The read. A lapsed card must never strand a device.
  await waitForSyncedNote(b, arriving, arrivingBody);

  // The write. Refused with the subscription's own status, and it stays put.
  const blocked = 'hosted lapsed write';
  const blockedBody = '# Written after the lapse\n';
  await b.writeNote(blocked, blockedBody);
  const refusal = await syncRefusal(b);
  assert(refusal.refused, `a lapsed account should not be able to push: ${refusal.detail}`);
  assert(
    refusal.statuses.includes(402),
    `the refusal should be 402 subscription_required: ${refusal.detail}`,
  );

  // Before anybody opens the account screen. The engine named the refusal, so
  // the banner is already earned.
  assertEqual(
    refusal.writeRefusal,
    'subscriptionRequired',
    'the cycle itself should report the refusal, not just a status code',
  );
  assertEqual(
    (await b.hostedRefusalBanner()).banner,
    'syncPaused',
    'the Sync paused banner must be up the moment the refused cycle ends',
  );
  await assertNeverArrives(a, blocked);

  // The banner's Subscribe: a checkout, then the held-back write goes up.
  const resubscribed = await b.hostedSubscribe();
  assert(resubscribed.billing?.entitled === true, 'checkout should entitle the account again');
  const cleared = await syncRefusal(b);
  assertEqual(cleared.writeRefusal, null, 'a cycle that was not refused clears the refusal');
  assertEqual((await b.hostedRefusalBanner()).banner, 'none', 'subscribing clears the banner');
  await waitForSyncedNote(a, blocked, blockedBody);
}

/** Sign out revokes the session and forgets the key. The notes stay. */
export async function hostedSignOutKeepsTheNotesOnDisk(a, _b, server) {
  await hostedConnect(a, server);

  const noteId = 'hosted sign out';
  const body = '# Mine\nThese notes are on this disk and stay there.';
  await a.writeNote(noteId, body);
  await a.syncNow();

  await a.hostedSignOut();

  const after = await a.hostedAccount();
  assertEqual(after.step, 'signIn', 'signing out puts the wizard back at its first screen');
  assertEqual(after.email, '', 'nobody is signed in after a sign out');

  assertEqual(await a.readNote(noteId), body, 'signing out must not touch the notes');
  const files = await a.listNotes();
  assert(
    files.some((file) => file.name === `${noteId}.md`),
    `the note file should still be on disk: ${JSON.stringify(files.map((file) => file.name))}`,
  );

  // And the device really is signed out: a sync has no session to run with.
  const refusal = await syncRefusal(a);
  assert(refusal.refused, `a signed-out device should not sync: ${refusal.detail}`);
}

/**
 * Deleting the account wants a sign-in from the last ten minutes: a device
 * that signed in longer ago is sent through the browser again, then the
 * deletion goes through. Sync stops with the purge date, the notes stay, and
 * restoring brings sync back.
 */
export async function hostedPendingDeletionThenRestore(a, _b, server) {
  // Signed in an hour ago, as far as the identity provider says.
  await hostedConnect(a, server, {}, { authTime: Math.floor(Date.now() / 1000) - 3600 });
  const noteId = 'hosted before deletion';
  const body = '# Kept\nOn this disk whatever happens to the account.';
  await a.writeNote(noteId, body);
  await a.syncNow();

  // The wizard already opened the browser (sign-in, checkout); only what the
  // deletion opens counts here.
  const openedBefore = (await a.hostedProgress()).opened.length;
  const pending = await a.deleteHostedAccount({ sub: server.sub });
  const opened = (await a.hostedProgress()).opened.slice(openedBefore);
  assertEqual(
    opened.length,
    1,
    `the deletion should have asked to sign in again (opened ${JSON.stringify(opened)})`,
  );
  assertEqual(
    new URL(opened[0]).searchParams.get('reauthenticate'),
    'true',
    'the second sign-in asks the provider for credentials again',
  );
  assertEqual(pending.step, 'pendingDeletion', 'a scheduled deletion is its own state');
  assert(
    pending.purgeAt && Date.parse(pending.purgeAt) > Date.now(),
    `a pending deletion says when it purges: ${pending.purgeAt}`,
  );

  const stopped = await syncRefusal(a);
  assert(stopped.refused, `sync stops while the deletion is pending: ${stopped.detail}`);
  // The engine reads the 403 `account_pending_deletion` as its own error
  // (SyncErrorKind::AccountPendingDeletion), so the cycle fails with it
  // rather than reporting a per-note failure.
  assert(
    /scheduled for deletion/.test(stopped.detail),
    `the refusal is the pending deletion: ${stopped.detail}`,
  );
  assertEqual(await a.readNote(noteId), body, 'a pending deletion leaves the notes on disk');

  const restored = await a.restoreHostedAccount();
  assertEqual(restored.step, 'ready', 'restoring puts the account back');
  assertEqual(restored.purgeAt, null, 'nothing is scheduled any more');
  const after = 'hosted after restore';
  await a.writeNote(after, '# Back\n');
  const resumed = await a.syncNow();
  assertEqual(
    resumed.summary.failures.length,
    0,
    `sync resumes after a restore: ${JSON.stringify(resumed.summary.failures)}`,
  );
}

/**
 * The devices list names both computers. Revoking the other one signs it out;
 * revoking this one signs this one out, exactly as Sign out does.
 */
export async function hostedRevokingADeviceSignsItOut(a, b, server) {
  await hostedConnect(a, server);
  await hostedConnect(b, server);

  const devices = await a.hostedDevices();
  const own = devices.filter((device) => device.current);
  const others = devices.filter((device) => !device.current);
  assertEqual(own.length, 1, `exactly one session is this device's: ${JSON.stringify(devices)}`);
  assert(
    own[0].deviceName?.endsWith(')'),
    `the desktop names itself with its OS: ${own[0].deviceName}`,
  );
  assert(others.length >= 1, `the other computer is listed: ${JSON.stringify(devices)}`);

  // Which of the others is B is the newest sign-in.
  const bSession = others.toSorted((x, y) => Date.parse(y.createdAt) - Date.parse(x.createdAt))[0];
  assertEqual((await a.revokeHostedDevice(bSession.id)).kind, 'revoked', 'B is signed out');
  const bAfter = await b.hostedAccount();
  assertEqual(bAfter.step, 'signIn', 'the revoked device is back at sign-in');

  assertEqual(
    (await a.revokeHostedDevice(own[0].id)).kind,
    'signedOut',
    'revoking this device signs it out',
  );
  assertEqual((await a.hostedAccount()).step, 'signIn', 'this device is back at sign-in');
}

/**
 * Waits for a note to arrive on a client that NOTHING is driving.
 *
 * The other waiters call `syncNow()` each pass, which is the opposite of what
 * this proves: the point is that the restarted app connected its hosted
 * session and started cycling on its own. So the only calls here are reads —
 * the sync status hook and the note itself. `lastSyncedAt` must also move past
 * the value the previous process left on disk, or a note that was already
 * there before the restart would pass this.
 */
async function waitForLaunchSync(client, id, expected, since, timeoutMs = 90_000) {
  const start = Date.now();
  let lastSyncedAt = since;
  let body = null;
  while (Date.now() - start < timeoutMs) {
    const status = await client.syncStatus().catch(() => null);
    lastSyncedAt = status?.appState?.lastSyncedAt ?? lastSyncedAt;
    body = await client.readNote(id).catch(() => null);
    if (body === expected && lastSyncedAt !== since) return;
    await sleep(1_000);
  }
  throw new Error(
    `${client.name}: the relaunched app never synced on its own ` +
      `(lastSyncedAt ${JSON.stringify(since)} → ${JSON.stringify(lastSyncedAt)}, ` +
      `${id} last read as ${JSON.stringify(body)}, wanted ${JSON.stringify(expected)})`,
  );
}

/**
 * A hosted device that is quit and reopened syncs at launch.
 *
 * Deliberately touches NO hosted hook after the restart. `hostedAccount()` and
 * `connectHosted()` both connect the session themselves, so either one would
 * re-create the Settings visit this exists to remove and the scenario would
 * pass on a build that never resumes at boot. B is left completely alone: the
 * proof is a cycle it ran and a note it fetched by itself.
 */
export async function hostedRestartSyncsAtLaunchWithoutOpeningSettings(a, b, server) {
  await hostedConnect(a, server);
  await hostedConnect(b, server);

  // A baseline both devices agree on, so the restart starts from a real
  // synced state rather than an empty one.
  const before = 'hosted before the restart';
  const beforeBody = '# Before\nBoth devices have this.';
  await a.writeNote(before, beforeBody);
  await a.syncNow();
  await waitForSyncedNote(b, before, beforeBody);
  const lastSyncedAt = (await b.syncStatus()).appState.lastSyncedAt;
  assert(lastSyncedAt !== null, 'B should have completed a cycle before it is restarted');

  // Quit and reopen B. The new process has no hosted session in memory; its
  // secrets are in the OS secret store, and only the boot credential load can
  // hand them back to the engine.
  await restartDesktopTauriInstance(b, REPO_ROOT, { env: { FUTO_HOSTED_SERVER: server.url } });

  const noteId = 'hosted after the restart';
  const body = '# After\nWritten on the other device while this one was closed.';
  await a.writeNote(noteId, body);
  await a.syncNow();

  await waitForLaunchSync(b, noteId, body, lastSyncedAt);

  // Nothing is asserted past here. `forgetHosted()` — how the suite drops a
  // device's hosted secrets between scenarios — is a no-op until something has
  // told the test hook which server this device is on, and the relaunched
  // process has never been told. Say it now, so a restart cannot leak a
  // signed-in vault into whatever runs next.
  await hostedConnect(b, server);
}
