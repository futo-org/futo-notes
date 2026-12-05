/**
 * The desktop IPC surface for agent pairing on a self-hosted server.
 *
 * Each function forwards one Tauri command over `futo_notes_sync::pairing`;
 * every rule (who may be removed, when the server is too old, what an invite
 * link holds) is Rust's. Failures reject with a `PairingErrorOutput`, a tagged
 * union the screens switch on.
 */

import { invoke } from './invoke';

import type {
  AccessListOutput,
  AccessSessionOutput,
  InviteAccessOutput,
  InviteOutput,
  InviteStatusOutput,
  PairingErrorOutput,
  PairingLinksOutput,
  PendingInviteOutput,
  ServerInfoOutput,
} from '$features/sync/syncContract.generated';

export type {
  AccessListOutput,
  AccessSessionOutput,
  InviteAccessOutput,
  InviteOutput,
  InviteStatusOutput,
  PairingErrorOutput,
  PairingLinksOutput,
  PendingInviteOutput,
  ServerInfoOutput,
};

/** The server's version and whether it can pair. Needs no session. */
export function serverInfo(serverUrl: string): Promise<ServerInfoOutput> {
  return invoke<ServerInfoOutput>('e2ee_server_info', { serverUrl });
}

/** Where the CLI and the server's update instructions live, and an invite's lifetime. */
export function pairingLinks(): Promise<PairingLinksOutput> {
  return invoke<PairingLinksOutput>('e2ee_pairing_links');
}

/** Creates a one-time invite. `link` holds the secret: show it, never log it. */
export function createInvite(access: InviteAccessOutput): Promise<InviteOutput> {
  return invoke<InviteOutput>('e2ee_invite_create', { access });
}

export function inviteStatus(id: string): Promise<InviteStatusOutput> {
  return invoke<InviteStatusOutput>('e2ee_invite_status', { id });
}

/** Cancels, then answers the invite's status after the cancel: `cancelled`, or `used` if redemption won. */
export function cancelInvite(id: string): Promise<InviteStatusOutput> {
  return invoke<InviteStatusOutput>('e2ee_invite_cancel', { id });
}

export function accessList(): Promise<AccessListOutput> {
  return invoke<AccessListOutput>('e2ee_access_list');
}

/** Ends an agent's session. A device is refused with `forbidden`. */
export function removeAccess(sessionId: string): Promise<void> {
  return invoke<void>('e2ee_access_remove', { sessionId });
}

/** A rejection from one of the commands above, read as the variant Rust sent. */
export function pairingErrorKind(error: unknown): PairingErrorOutput['kind'] | null {
  if (typeof error !== 'object' || error === null || !('kind' in error)) return null;
  const kind = (error as { kind: unknown }).kind;
  return typeof kind === 'string' ? (kind as PairingErrorOutput['kind']) : null;
}
