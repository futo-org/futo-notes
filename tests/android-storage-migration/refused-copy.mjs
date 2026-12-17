/**
 * One story of tests/android-storage-migration.mjs, apart so each file stays small: a
 * copy is only worth switching to if the next launch will open it. The launch check gives
 * up on a folder holding more than 1000 folders, so a copy that big must keep the source
 * rather than remove the only copy the app could still open.
 */

import { quoteForDeviceShell as quote } from '../lib/android/adbClient.mjs';
import {
  APP_VAULT,
  CHOSEN_VAULT_TOO_WIDE,
  OWNER_MARKER,
  adb,
  device,
  vaultContents,
  switchStorageTo,
  confirmStorageSwitch,
  waitForNoteListOn,
} from './harness.mjs';

/** Reaching App storage again (opened as it is, mark and all) is part of the story. */
export const REFUSED_COPY_CREATIONS = [
  `app/${OWNER_MARKER}`,
  'app/.txt-migration-done',
  'app/Groceries.md',
  'app/Welcome.md',
];

export async function refusedCopyKeepsSource() {
  await switchStorageTo('APP');
  await confirmStorageSwitch();
  await waitForNoteListOn('APP');
  const wide = `${APP_VAULT}/wide`;
  const noteBefore = vaultContents(APP_VAULT).note;
  const tooWide = CHOSEN_VAULT_TOO_WIDE;
  try {
    adb.shell(
      `mkdir -p ${quote(tooWide)} ${quote(wide)} && cd ${quote(wide)} && ` +
        'i=0; while [ $i -le 1000 ]; do mkdir "f$i"; i=$((i+1)); done',
    );
    await switchStorageTo('DEVICE', tooWide);
    await confirmStorageSwitch();
    await device.waitForState(
      'the refused copy to leave the app on App storage',
      (snapshot) =>
        snapshot.storageMode === 'APP' && snapshot.shellVisible && !snapshot.movingNotes,
    );
    if (!adb.exists(`${wide}/f1000`)) {
      throw new Error('the App-storage source was removed although its copy cannot be reopened');
    }
    if (vaultContents(APP_VAULT).note !== noteBefore) {
      throw new Error('the App-storage note changed although the switch was refused');
    }
    if ((await device.waitUntilReady()).vaultPath.endsWith(`/${tooWide.split('/').pop()}`)) {
      throw new Error('the app switched to a copy its next launch would refuse');
    }
  } finally {
    adb.removeDir(wide);
  }
}
