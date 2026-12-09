import type { AccessSessionOutput } from '$lib/platform/tauri';
import { confirmDialog } from '$shared/dialogs/confirmDialog';
import { localizedText } from '$shared/localization';

/**
 * What the hosted section asks before each step that cannot be taken back, in
 * the person's language. Each settles `true` only when they confirmed.
 */

export function confirmDeleteAccount(): Promise<boolean> {
  return confirmDialog(localizedText('sync.hosted.account.delete.confirmationBody'), {
    title: localizedText('sync.hosted.account.delete.confirmationTitle'),
    kind: 'warning',
    confirmLabelKey: 'sync.hosted.account.delete.confirmAction',
  });
}

/** Revoking this device is signing it out, and says so. */
export function confirmRevokeDevice(
  device: Pick<AccessSessionOutput, 'deviceName' | 'userAgent' | 'current'>,
): Promise<boolean> {
  const name = device.deviceName ?? device.userAgent;
  return confirmDialog(
    device.current
      ? localizedText('sync.hosted.devices.revokeThis.confirmationBody')
      : localizedText('sync.hosted.devices.revoke.confirmationBody', { device: name }),
    {
      title: localizedText('sync.hosted.devices.revoke.confirmationTitle'),
      kind: 'warning',
      confirmLabelKey: 'sync.hosted.devices.revoke.action',
    },
  );
}

export function confirmSignOut(): Promise<boolean> {
  return confirmDialog(localizedText('sync.hosted.signOut.confirmationBody'), {
    title: localizedText('sync.hosted.signOut.confirmationTitle'),
    kind: 'warning',
  });
}

export function confirmForgetVault(): Promise<boolean> {
  return confirmDialog(localizedText('sync.hosted.signIn.forgetVault.confirmationBody'), {
    title: localizedText('sync.hosted.signIn.forgetVault.confirmationTitle'),
    kind: 'warning',
    confirmLabelKey: 'sync.hosted.signIn.forgetVault.confirmAction',
  });
}

/** A new recovery key ends the old one the moment it appears. */
export function confirmNewRecoveryKey(): Promise<boolean> {
  return confirmDialog(localizedText('sync.hosted.account.newRecoveryKeyConfirmation.body'), {
    title: localizedText('sync.hosted.account.newRecoveryKeyConfirmation.title'),
    kind: 'warning',
    confirmLabelKey: 'sync.hosted.account.newRecoveryKeyConfirmation.confirmAction',
  });
}
