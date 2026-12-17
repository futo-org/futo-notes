#!/usr/bin/env node
/**
 * User-level regression for the Android storage-location switch
 * (docs/spec/settings.md — Storage).
 *
 * Drives the REAL native app on a device/emulator and asserts what actually lands
 * on disk:
 *
 *   App storage  → Device storage   (empty target: copied, source removed)
 *   Device storage → App storage    (empty target: copied, Device source RETAINED
 *                                    as a backup — other apps can write it
 *                                    outside our migration gate)
 *   App storage  → Device storage   (target now holds that diverged backup, so it
 *                                    is OPENED after a confirmation: nothing
 *                                    copied, merged, or deleted)
 *   App storage  → a chosen Device folder (empty: copied there)
 *   chosen folder → another Device folder (never copied: opened as it is)
 *   a lost grant restored in Android's Settings (notes open on return)
 *   a folder picked in Settings (switched to only by the storage screen's Use;
 *                                the default folder is not offered while in use)
 *   a chosen folder that vanishes while the app runs (named over the app, back
 *                                with Try again)
 *   a chosen folder gone at launch  (named, never recreated; choosing another
 *                                    forgets the self-hosted sync password)
 *
 * Guards two regressions. The "Moving notes…" hang: the pre-migration editor
 * freeze used to await a WebView round-trip that a window-detached, pre-warmed
 * WebView could never dispatch, so every switch stalled on the blocking overlay
 * with no error and no way out. And the dead end after it: an occupied target was
 * refused outright, so the retained Device backup permanently blocked ever
 * switching back to Device storage.
 *
 * Waits are on the app's own reported state or on the filesystem, never on a
 * fixed sleep, so a re-introduced hang fails loudly instead of flaking. The
 * switches run through the debug build's `storage-mode` hook — the same entry
 * point Settings calls — and the last story taps the real Settings path, so a
 * broken picker, permission rationale, or confirmation dialog cannot pass
 * unnoticed. See tests/lib/android/ and the /verify skill's references/android.md.
 *
 * Requires an emulator/device with the DEBUG app installed (`just android-native`)
 * and honors $ANDROID_SERIAL. Not wired into CI: GitLab runners have no emulator.
 *
 * Usage:
 *   just test-android-storage
 *   node tests/android-storage-migration.mjs
 */

import { quoteForDeviceShell as quote } from './lib/android/adbClient.mjs';
import {
  PACKAGE,
  DEVICE_VAULT,
  APP_VAULT,
  CHOSEN_NAME,
  CHOSEN_VAULT,
  CHOSEN_AWAY_VAULT,
  OWNER_MARKER,
  SEEDED_NOTE,
  SEEDED_BODY,
  EDITED_BODY,
  device,
  adb,
  vaultContents,
  waitForVaultAt,
  waitForNoteListOn,
  resetInstall,
  completeFirstRunOnAppStorage,
  seedSecondNote,
  seedHostedCredential,
  switchStorageTo,
  waitForVaultFolder,
  confirmStorageSwitch,
  tapThroughStoragePicker,
  results,
  check,
  cleanupRun,
} from './android-storage-migration/harness.mjs';
import {
  refusedCopyKeepsSource,
  REFUSED_COPY_CREATIONS,
} from './android-storage-migration/refused-copy.mjs';

async function main() {
  device.requireReady();
  console.log(`Storage-migration stories on ${device.serial ?? 'the connected device'}:\n`);

  await check(
    'first run picks App storage',
    async () => {
      resetInstall();
      await completeFirstRunOnAppStorage();
      await device.waitForState(
        'the app to come up on App storage',
        (snapshot) => snapshot.storageMode === 'APP' && snapshot.shellVisible,
      );
    },
    { expectedCreations: ['app/.txt-migration-done', 'app/Welcome.md'] },
  );

  await check(
    'App storage → Device storage moves the vault and removes the source',
    async () => {
      seedSecondNote(APP_VAULT);
      await switchStorageTo('DEVICE');
      await device.waitForLabel(
        'Your notes will be copied to “FUTO Notes Dev”, then removed from App storage.',
      );
      await confirmStorageSwitch();
      await waitForVaultAt(DEVICE_VAULT, 'DEVICE');
      if (adb.exists(APP_VAULT)) {
        throw new Error('the App-storage source survived a finalized migration');
      }
    },
    {
      expectedCreations: [
        'device/.txt-migration-done',
        `device/${OWNER_MARKER}`,
        'device/Groceries.md',
        'device/Welcome.md',
      ],
    },
  );

  await check('the app relaunches on the Device vault without stalling', async () => {
    await waitForNoteListOn('DEVICE');
  });

  // A copy asks first, and says where the notes end up; Cancel changes nothing.
  await check('a copy into App storage asks first, and Cancel copies nothing', async () => {
    await switchStorageTo('APP');
    await device.waitForLabel(
      'Your notes will be copied to App storage. They’ll stay in “FUTO Notes Dev” too.',
    );
    await device.tap('Cancel', { scroll: false });
    await device.waitForState(
      'the confirmation to close',
      (snapshot) => !snapshot.awaitingStorageConfirmation,
    );
    if ((await device.state()).storageMode !== 'DEVICE') {
      throw new Error('Cancel must leave Device storage in use');
    }
  });

  await check(
    'Device → App copies, then reopening the original Device folder keeps its hosted sign-in',
    async () => {
      const hostedCredentialSaved = await seedHostedCredential();
      await switchStorageTo('APP');
      await confirmStorageSwitch();
      await waitForVaultAt(APP_VAULT, 'APP');
      // Policy: a Device source is never deleted — other apps can write it
      // outside FUTO Notes' migration gate (docs/spec/settings.md).
      if (!vaultContents(DEVICE_VAULT).entries.includes('Welcome.md')) {
        throw new Error('the Device source must be retained as a backup, not deleted');
      }
      if (!hostedCredentialSaved())
        throw new Error('the hosted credential did not survive the outgoing copy');
      await switchStorageTo('DEVICE');
      await device.waitForLabel('Switch to using “FUTO Notes Dev”?');
      await confirmStorageSwitch();
      await waitForNoteListOn('DEVICE');
      if (!hostedCredentialSaved())
        throw new Error('reopening the Device folder cleared its hosted credential');
      if (vaultContents(APP_VAULT).note !== SEEDED_BODY) {
        throw new Error('the return switch ran a migration and removed the App vault');
      }
    },
    {
      // The copy carries the Device source's owner mark into App storage with the rest of the
      // folder (App storage is never checked against it).
      expectedCreations: [
        'app/.txt-migration-done',
        `app/${OWNER_MARKER}`,
        'app/Groceries.md',
        'app/Welcome.md',
      ],
    },
  );

  // The round trip the old "destination already contains different files"
  // refusal made impossible: the retained Device backup permanently blocked
  // ever switching back to Device storage.
  await check(
    'switching back to a diverged Device folder opens it instead of refusing',
    async () => {
      await switchStorageTo('APP');
      await confirmStorageSwitch();
      await waitForNoteListOn('APP');
      adb.writeFile(`${APP_VAULT}/${SEEDED_NOTE}`, EDITED_BODY);
      await switchStorageTo('DEVICE');
      await confirmStorageSwitch();
      await waitForNoteListOn('DEVICE');
      // Opened, not copied: the Device folder still holds its own older note...
      if (vaultContents(DEVICE_VAULT).note !== SEEDED_BODY) {
        throw new Error('opening a folder must not overwrite what it already holds');
      }
      // ...and nothing was deleted: the edit is still in the App folder.
      if (vaultContents(APP_VAULT).note !== EDITED_BODY) {
        throw new Error('the previous folder must keep its notes, including the newer edit');
      }
    },
  );

  // The dimmed Device card's swap icon is no dead zone: a press there selects
  // the card like anywhere else on it, and only then is it a button.
  await check('a press on the dimmed swap icon selects Device storage', async () => {
    await device.waitUntilReady();
    await device.tap('Settings', { scroll: false });
    await device.tap('Storage location');
    await device.waitForLabel('Where should your notes live?');
    try {
      // Read where the button is while the card is selected: dimmed, it is only
      // an icon on the card, with no label of its own.
      const swap = await device.waitForLabel('Change folder');
      // The Change folder button is live only while Device storage is selected;
      // dimmed, the card shows a bare icon (an older build kept a disabled button).
      const changeFolderLive = () =>
        device.uiNodes({ refresh: true }).find((node) => node.label === 'Change folder')
          ?.enabled === true;
      await device.tap('App storage');
      await device.waitFor('App storage to be selected', () => !changeFolderLive());
      device.adb.tapPoint(swap.x, swap.y);
      await device.waitFor('the swap icon to select Device storage', changeFolderLive);
      await device.tap('Change folder', { scroll: false });
      await device.waitForLabel('Open a storage space first.');
    } finally {
      // Back to the note list whatever happened, so a failure here stays here.
      const onNoteList = () =>
        device.uiNodes({ refresh: true }).some((node) => node.label === 'New note');
      for (let presses = 0; presses < 4 && !onNoteList(); presses++) device.back();
    }
    await device.waitForLabel('New note');
  });

  // Everything above drives the hook, which posts to the same entry point the
  // picker calls. This one walks the real Settings taps, so a broken picker,
  // permission rationale, or confirmation dialog cannot pass unnoticed.
  await check('the real Settings path switches storage and states both sides', async () => {
    const before = await device.waitUntilReady();
    await tapThroughStoragePicker('App storage');
    await device.waitForLabel('Switch to using “App storage”?');
    const shown = device
      .uiNodes()
      .map((node) => node.label)
      .join(' ');
    // Derived from the app's own state, not hardcoded: which folder is "current"
    // depends on where the previous story left it. The target's age is what tells
    // an old backup from a live folder.
    const currentFolder = before.vaultPath.split('/').pop();
    for (const expected of [
      `${before.notes} notes`,
      currentFolder,
      'stay where they are',
      'Last changed:',
    ]) {
      if (!shown.includes(expected)) {
        throw new Error(`the confirmation never stated ${JSON.stringify(expected)}`);
      }
    }
    // Once only: a dialog that closes between the look and the tap would leave a
    // retry landing on the storage screen underneath.
    await device.tap('Continue', { scroll: false });
    await waitForNoteListOn('APP');
  });

  await check(
    'App storage → a chosen, empty Device folder copies the vault there',
    async () => {
      adb.shell(`mkdir -p '${CHOSEN_VAULT}'`);
      await switchStorageTo('DEVICE', CHOSEN_VAULT);
      await confirmStorageSwitch();
      await waitForVaultFolder(CHOSEN_VAULT);
      if (vaultContents(CHOSEN_VAULT).note !== EDITED_BODY) {
        throw new Error("the chosen folder must hold the App vault's notes");
      }
    },
    {
      expectedCreations: [
        'chosen/.txt-migration-done',
        `chosen/${OWNER_MARKER}`,
        'chosen/Groceries.md',
        'chosen/Welcome.md',
      ],
    },
  );

  // Moving between two Device folders never copies, so the old folder keeps its
  // notes and the new one is opened exactly as it is.
  await check('choosing another Device folder opens it as it is', async () => {
    await switchStorageTo('DEVICE');
    await confirmStorageSwitch();
    await waitForVaultFolder(DEVICE_VAULT);
    if (vaultContents(DEVICE_VAULT).note !== SEEDED_BODY) {
      throw new Error('opening a folder must not overwrite what it already holds');
    }
    if (vaultContents(CHOSEN_VAULT).note !== EDITED_BODY) {
      throw new Error('the previous folder must keep its notes');
    }
  });

  // The user reads the folder on the access screen and turns the grant on in
  // Android's own Settings instead of tapping Grant access.
  await check('a grant restored outside the app opens the notes on return', async () => {
    adb.forceStop();
    // `ignore`, not `default`: on the API 36 image `default` leaves the effective mode
    // `allow`, so the grant screen never appears. A revoke that did not take fails here,
    // not as a pass that never exercised the screen (M11).
    adb.shell(`appops set --uid ${PACKAGE} MANAGE_EXTERNAL_STORAGE ignore`);
    const revoked = adb.shell(`appops get --uid ${PACKAGE} MANAGE_EXTERNAL_STORAGE`);
    if (!/MANAGE_EXTERNAL_STORAGE: ignore/.test(revoked)) {
      throw new Error(`the All-files grant was not revoked: ${revoked.trim()}`);
    }
    device.launch();
    await device.waitForLabel('Allow access to your files');
    const pid = adb.shell(`pidof ${PACKAGE}`).trim();
    device.home();
    adb.shell(`appops set --uid ${PACKAGE} MANAGE_EXTERNAL_STORAGE allow`);
    device.launch();
    await waitForNoteListOn('DEVICE');
    // A fresh process opens the notes at launch anyway, which proves nothing.
    if (adb.shell(`pidof ${PACKAGE}`).trim() !== pid) {
      throw new Error('the app restarted, so the return to it was never tested');
    }
  });

  // The picker only picks: nothing switches until the storage screen's Use, and
  // the confirmation comes after that press.
  await check('a folder picked in Settings is switched to only by Use', async () => {
    const chosenName = CHOSEN_NAME;
    const useChosen = `Use “${chosenName}”`;
    const before = await device.waitUntilReady();
    await device.tap('Settings', { scroll: false });
    await device.tap('Storage location');
    await device.waitForLabel('Where should your notes live?');
    // The stories above leave the app on the default folder, which the picker
    // must not offer again.
    if (!before.vaultPath.endsWith(DEVICE_VAULT.replace('/sdcard', ''))) {
      throw new Error(`expected to start on the default folder, not ${before.vaultPath}`);
    }
    await device.tap('Change folder');
    await device.waitForLabel('Choose a folder');
    if (device.uiNodes().some((node) => node.label?.includes('Use the default folder'))) {
      throw new Error('the picker offered the default folder while it is the current one');
    }
    // The storage space's name is the OS's own ("Internal shared storage" on AOSP).
    await device.tap('Internal storage', { matchLabel: (label) => label?.startsWith('Internal') });
    await device.tap('Documents');
    await device.tap(chosenName);
    await device.tap(useChosen, { scroll: false });
    await device.waitForLabel('Where should your notes live?');
    const picked = await device.waitUntilReady();
    if (picked.vaultPath !== before.vaultPath || picked.awaitingStorageConfirmation) {
      throw new Error('picking a folder switched storage before Use was pressed');
    }
    await device.tap(useChosen, { scroll: false });
    await confirmStorageSwitch();
    await waitForVaultFolder(CHOSEN_VAULT);
  });

  // Starts where the story above left the app: on the chosen folder.
  await check('a chosen folder that vanishes while the app runs is named over it', async () => {
    const away = CHOSEN_AWAY_VAULT;
    await device.waitUntilReady();
    adb.shell(`mv ${quote(CHOSEN_VAULT)} ${quote(away)}`);
    // The return to the app rescans, and the store answers that the folder is gone.
    device.home();
    device.launch();
    await device.waitForState(
      'the missing-folder screen over the open app',
      (snapshot) => snapshot.missingFolder?.endsWith(`/${CHOSEN_NAME}`) && snapshot.shellVisible,
    );
    if (adb.exists(CHOSEN_VAULT)) throw new Error('the vanished folder was recreated');
    adb.shell(`mv ${quote(away)} ${quote(CHOSEN_VAULT)}`);
    await device.tap('Try again', { scroll: false });
    await device.waitForState(
      'the notes back after Try again',
      (snapshot) => snapshot.missingFolder == null && snapshot.shellVisible,
    );
  });

  // Another folder chosen there must not be connected to the gone folder's
  // server by the app-wide self-hosted password.
  await check(
    'a chosen folder gone at launch is named, never recreated, and replaced',
    async () => {
      await device.callHook('seed-sync-password');
      adb.forceStop();
      adb.removeDir(CHOSEN_VAULT);
      device.launch();
      await device.waitForState('the missing-folder screen', (snapshot) =>
        snapshot.missingFolder?.endsWith(`/${CHOSEN_NAME}`),
      );
      if (adb.exists(CHOSEN_VAULT)) throw new Error('the missing folder was recreated');
      if (!(await device.waitUntilReady()).syncPasswordSaved) {
        throw new Error('the seeded password did not survive the relaunch, so nothing is tested');
      }
      await device.tap('Choose another folder', { scroll: false });
      await device.waitForLabel('Choose a folder');
      await device.tap('Use the default folder');
      await waitForVaultFolder(DEVICE_VAULT);
      if ((await device.waitUntilReady()).syncPasswordSaved) {
        throw new Error('the self-hosted password survived opening another folder');
      }
    },
  );

  await check(
    'a copy the next launch would refuse keeps the source and says so',
    refusedCopyKeepsSource,
    { expectedCreations: REFUSED_COPY_CREATIONS },
  );

  const failed = results.filter((result) => !result.pass);
  console.log(`\n${results.length - failed.length}/${results.length} passed`);
  if (failed.length > 0) {
    console.log('\nFailures:');
    for (const result of failed) console.log(`  ${result.name}: ${result.error}`);
    process.exitCode = 1;
  }
}

main()
  .catch((error) => {
    console.error(error);
    process.exitCode = 1;
  })
  .finally(() => {
    // This run's own folders only (harness.mjs: their names carry the run id).
    try {
      cleanupRun();
    } catch (error) {
      console.error(`cleanup: ${error.message}`);
    }
  });
