/**
 * Agent pairing on a self-hosted server, as the Sync settings show it: the
 * server's version, the pair flow (choose access → invite → connected or
 * expired), and Devices & access.
 *
 * Rust owns every rule (`futo_notes_sync::pairing`): whether the server can
 * pair, what an invite holds, who may be removed. This only holds which screen
 * is up, polls while an invite is on screen, and counts down to the server's
 * own `expires_at` — a display, never a second clock deciding anything.
 */

import { recordPuppetCopy } from '$app/puppet/puppetRegistry';
import { getPlatformFS } from '$lib/platform';
import { openExternalUrl } from '$lib/platform/openExternalUrl';
import {
  accessList,
  cancelInvite,
  createInvite,
  inviteStatus,
  pairingErrorKind,
  pairingLinks,
  removeAccess,
  serverInfo,
  type AccessListOutput,
  type AccessSessionOutput,
  type InviteAccessOutput,
  type InviteOutput,
  type PairingLinksOutput,
  type ServerInfoOutput,
} from '$lib/platform/tauri';
import { formatCountdown, secondsUntil } from '$features/sync/pairingCountdown';
import { withSelfHostedSession } from '$features/sync/syncServiceE2ee';
import { confirmRevokeDevice } from '$features/settings/hostedConfirmations';
import { confirmDialog } from '$shared/dialogs/confirmDialog';
import {
  localizedText,
  resolveLocalizedMessage,
  type LocalizedMessage,
} from '$shared/localization';

/** How often an invite on screen asks whether it was used. */
export const INVITE_POLL_MS = 2_000;
/** How long "Copied" replaces "Copy prompt". */
export const COPIED_MS = 2_000;

export type PairPhase = 'choose' | 'creating' | 'invite' | 'used' | 'expired';

/**
 * The name a session goes by on screen: its own, else the User-Agent it signed in with (both
 * user data, verbatim), else "Unnamed device".
 */
export function sessionName(
  session: Pick<AccessSessionOutput, 'deviceName' | 'userAgent'> | null,
): string {
  return session?.deviceName ?? (session?.userAgent || localizedText('sync.access.unnamedDevice'));
}

/** What a hosted screen lends the pairing dialogs: how a row is removed there. */
export interface HostedPairing {
  /** Removes a row through the hosted revoke; this device's own row signs this device out. */
  revokeSession(sessionId: string): Promise<void>;
  /** The server refused the hosted session: the hosted screen reads its step again (sign in). */
  sessionRefused(): void;
}

/** An RFC 3339 time from the server as epoch ms, or null when unreadable. */
export function serverTime(value: string): number | null {
  const parsed = Date.parse(value);
  return Number.isNaN(parsed) ? null : parsed;
}

/**
 * A call over the app's own sync session. The app's password session lives a
 * fixed 7 days, so `accessRemoved` here usually means it expired, not that
 * anyone removed this device: sign in again with the stored password and try
 * once more, as a sync cycle does.
 */
function overPasswordSession<T>(call: () => Promise<T>): Promise<T> {
  return withSelfHostedSession(call, (error) => pairingErrorKind(error) === 'accessRemoved');
}

/** The pair screen's message for a failed call. */
function pairFailure(kind: ReturnType<typeof pairingErrorKind>): LocalizedMessage {
  return {
    path:
      kind === 'signInAgain'
        ? 'sync.hosted.errors.signInAgain'
        : kind === 'network'
          ? 'sync.pairing.errorNetwork'
          : 'sync.pairing.errorGeneric',
  };
}

export class AgentPairing {
  /** Null until the server has answered (or failed to). */
  info = $state<ServerInfoOutput | null>(null);
  infoLoaded = $state(false);
  links = $state<PairingLinksOutput | null>(null);
  /** Sessions plus unused invites, for the Devices & access row. */
  accessCount = $state<number | null>(null);
  /** The access list's `pairing`: false for a hosted server from before pairing. Null until loaded. */
  accessPairing = $state<boolean | null>(null);

  pairOpen = $state(false);
  pairPhase = $state<PairPhase>('choose');
  pairAccess = $state<InviteAccessOutput>('write');
  invite = $state<InviteOutput | null>(null);
  /** The session the invite created, once used; null if it is already gone. */
  connectedSession = $state<AccessSessionOutput | null>(null);
  copied = $state(false);
  pairError = $state<LocalizedMessage | null>(null);
  /** Ticks each second while a countdown is on screen. */
  now = $state(Date.now());

  devicesOpen = $state(false);
  list = $state<AccessListOutput | null>(null);
  listFailed = $state(false);
  selectedAgentId = $state<string | null>(null);
  devicesError = $state<LocalizedMessage | null>(null);

  /** A hosted session was refused: the screens say "sign in again", never retry. */
  signInAgain = $state(false);

  readonly #serverUrl: string;
  readonly #hosted: HostedPairing | null;
  #pollTimer: ReturnType<typeof setTimeout> | null = null;
  #tickTimer: ReturnType<typeof setInterval> | null = null;
  #copiedTimer: ReturnType<typeof setTimeout> | null = null;
  /** Bumped whenever the invite on screen changes, so a late poll answer is dropped. */
  #generation = 0;

  constructor(serverUrl: string, hosted: HostedPairing | null = null) {
    this.#serverUrl = serverUrl;
    this.#hosted = hosted;
  }

  /** Self-hosted: heal an expired password session once. Hosted: the call as it is. */
  #overSession<T>(call: () => Promise<T>): Promise<T> {
    return (this.#hosted ? call() : overPasswordSession(call)).catch((error: unknown) => {
      if (pairingErrorKind(error) === 'signInAgain') {
        this.signInAgain = true;
        this.#hosted?.sessionRefused();
      }
      throw error;
    });
  }

  /** The server can pair; false only once it has said so. On hosted the access
   *  list says (`ServerInfo` is not the gate there); self-hosted, `GET /` does. */
  get pairingSupported(): boolean {
    if (this.#hosted) return this.accessPairing !== false;
    return this.info?.pairing ?? true;
  }

  /** A self-hosted server too old to pair: the notice and update link. */
  get tooOld(): boolean {
    return !this.#hosted && this.info !== null && !this.info.pairing;
  }

  get versionText(): string {
    if (!this.infoLoaded) return '';
    return this.info?.version ? this.info.version : localizedText('sync.serverInfo.versionUnknown');
  }

  get prompt(): string {
    const invite = this.invite;
    const links = this.links;
    if (!invite || !links) return '';
    return localizedText(
      invite.access === 'read' ? 'sync.pairing.promptRead' : 'sync.pairing.promptWrite',
      { cliUrl: links.cliInfoUrl, link: invite.link, minutes: links.inviteMinutes },
    );
  }

  get remaining(): string {
    return this.invite ? formatCountdown(secondsUntil(this.invite.expiresAt, this.now)) : '';
  }

  get pairErrorText(): string {
    return this.pairError ? resolveLocalizedMessage(this.pairError) : '';
  }

  get devicesErrorText(): string {
    if (this.signInAgain) return localizedText('sync.hosted.errors.signInAgain');
    return this.devicesError ? resolveLocalizedMessage(this.devicesError) : '';
  }

  get selectedAgent(): AccessSessionOutput | null {
    return this.list?.sessions.find((session) => session.id === this.selectedAgentId) ?? null;
  }

  /** Un-awaited from the screen: the rows paint at once and fill in (M1). */
  async load(): Promise<void> {
    const [info, links] = await Promise.allSettled([serverInfo(this.#serverUrl), pairingLinks()]);
    this.info = info.status === 'fulfilled' ? info.value : null;
    if (links.status === 'fulfilled') this.links = links.value;
    this.infoLoaded = true;
    if (this.#hosted || this.info?.pairing) await this.refreshCount();
  }

  async refreshCount(): Promise<void> {
    try {
      const list = await this.#overSession(() => accessList());
      this.accessCount = list.sessions.length + list.invites.length;
      this.accessPairing = list.pairing;
    } catch (error) {
      console.warn('[pairing] could not count devices and access:', pairingErrorKind(error));
    }
  }

  openUpdateInstructions(): void {
    if (this.links) openExternalUrl(this.links.serverUpdateUrl);
  }

  // ── Pair a device or agent ───────────────────────────────────────────────

  openPair(): void {
    this.#endInvite();
    this.pairPhase = 'choose';
    this.pairAccess = 'write';
    this.pairError = null;
    this.pairOpen = true;
  }

  /** Leaving the screen does not cancel the invite: it stays usable until it expires. */
  closePair(): void {
    this.pairOpen = false;
    this.#endInvite();
    void this.refreshCount();
  }

  async createInvite(): Promise<void> {
    if (this.pairPhase === 'creating') return;
    this.pairPhase = 'creating';
    this.pairError = null;
    try {
      if (!this.links) this.links = await pairingLinks();
      const invite = await this.#overSession(() => createInvite(this.pairAccess));
      if (!this.pairOpen) return;
      this.#showInvite(invite);
    } catch (error) {
      const kind = pairingErrorKind(error);
      console.warn('[pairing] could not create an invite:', kind);
      if (kind === 'serverTooOld' && this.info) this.info = { ...this.info, pairing: false };
      this.pairError = pairFailure(kind);
      this.pairPhase = 'choose';
      if (kind === 'serverTooOld') this.closePair();
    }
  }

  async copyPrompt(): Promise<void> {
    const prompt = this.prompt;
    if (!prompt) return;
    await (await getPlatformFS()).writeClipboardText(prompt);
    recordPuppetCopy(prompt);
    this.copied = true;
    if (this.#copiedTimer) clearTimeout(this.#copiedTimer);
    this.#copiedTimer = setTimeout(() => (this.copied = false), COPIED_MS);
  }

  /** The screen closes only once the server says the invite is cancelled or
   *  expired. One used meanwhile shows "Invite used"; a failed call keeps the
   *  invite on screen with the error. */
  async cancelInvite(): Promise<void> {
    const invite = this.invite;
    if (!invite) {
      this.closePair();
      return;
    }
    let status;
    try {
      status = await this.#overSession(() => cancelInvite(invite.id));
    } catch (error) {
      const kind = pairingErrorKind(error);
      console.warn('[pairing] could not cancel the invite:', kind);
      if (this.invite?.id === invite.id) this.pairError = pairFailure(kind);
      return;
    }
    if (this.invite?.id !== invite.id) return;
    this.pairError = null;
    if (status.kind === 'used') {
      this.#generation += 1;
      this.#stopTimers();
      this.connectedSession = status.session;
      this.pairPhase = 'used';
    } else {
      this.closePair();
    }
  }

  /** From the connected view: the agent that just came in is not who the person meant. */
  async removeConnected(): Promise<void> {
    const session = this.connectedSession;
    if (!session) return;
    const removed = await this.#remove(session);
    if (removed) this.closePair();
    else if (removed === false) this.pairError = { path: 'sync.access.removeFailed' };
  }

  #showInvite(invite: InviteOutput): void {
    this.#endInvite();
    this.invite = invite;
    this.copied = false;
    this.pairPhase = 'invite';
    this.now = Date.now();
    this.#tickTimer = setInterval(() => (this.now = Date.now()), 1_000);
    this.#schedulePoll(this.#generation);
  }

  #schedulePoll(generation: number): void {
    this.#pollTimer = setTimeout(() => void this.#poll(generation), INVITE_POLL_MS);
  }

  async #poll(generation: number): Promise<void> {
    const invite = this.invite;
    if (!invite || generation !== this.#generation) return;
    let status;
    try {
      status = await this.#overSession(() => inviteStatus(invite.id));
    } catch (error) {
      // A missed answer is not an outcome: ask again.
      console.warn('[pairing] invite status failed:', pairingErrorKind(error));
      if (generation === this.#generation) this.#schedulePoll(generation);
      return;
    }
    if (generation !== this.#generation) return;
    switch (status.kind) {
      case 'pending':
        this.#schedulePoll(generation);
        return;
      case 'used':
        this.#stopTimers();
        this.connectedSession = status.session;
        this.pairPhase = 'used';
        return;
      case 'expired':
        this.#stopTimers();
        this.pairPhase = 'expired';
        return;
      case 'cancelled':
        // Cancelled elsewhere (Devices & access, another device): nothing left to show.
        this.closePair();
        return;
    }
  }

  #stopTimers(): void {
    if (this.#pollTimer) clearTimeout(this.#pollTimer);
    if (this.#tickTimer) clearInterval(this.#tickTimer);
    this.#pollTimer = null;
    this.#tickTimer = null;
  }

  #endInvite(): void {
    this.#generation += 1;
    this.#stopTimers();
    this.invite = null;
    this.connectedSession = null;
  }

  // ── Devices & access ─────────────────────────────────────────────────────

  openDevices(): void {
    this.signInAgain = false;
    this.devicesOpen = true;
    this.selectedAgentId = null;
    this.devicesError = null;
    void this.reloadList();
  }

  closeDevices(): void {
    this.devicesOpen = false;
    this.selectedAgentId = null;
  }

  async reloadList(): Promise<void> {
    this.listFailed = false;
    try {
      const list = await this.#overSession(() => accessList());
      this.list = list;
      this.accessCount = list.sessions.length + list.invites.length;
      this.accessPairing = list.pairing;
    } catch (error) {
      console.warn('[pairing] could not load devices and access:', pairingErrorKind(error));
      this.listFailed = true;
    }
  }

  openAgent(sessionId: string): void {
    this.selectedAgentId = sessionId;
    this.devicesError = null;
  }

  backToDevices(): void {
    this.selectedAgentId = null;
    this.devicesError = null;
  }

  async removeSelectedAgent(): Promise<void> {
    const session = this.selectedAgent;
    if (!session) return;
    const removed = await this.#remove(session);
    if (removed) {
      this.selectedAgentId = null;
      await this.reloadList();
    } else if (removed === false) {
      this.devicesError = { path: 'sync.access.removeFailed' };
    }
  }

  /** A hosted device row's Remove: asks first, then the hosted revoke. */
  async removeDevice(sessionId: string): Promise<void> {
    const session = this.list?.sessions.find((candidate) => candidate.id === sessionId);
    if (!session) return;
    const removed = await this.#remove(session);
    if (removed) await this.reloadList();
    else if (removed === false) this.devicesError = { path: 'sync.access.removeFailed' };
  }

  /** From Devices & access: the reload shows an invite used meanwhile as the session it made. */
  async cancelListedInvite(inviteId: string): Promise<void> {
    try {
      await this.#overSession(() => cancelInvite(inviteId));
    } catch (error) {
      console.warn('[pairing] could not cancel the invite:', pairingErrorKind(error));
    }
    await this.reloadList();
  }

  /** Asks first; true once the agent is gone (or was already), false if it is still there,
   *  null if the person kept it. */
  async #remove(session: AccessSessionOutput): Promise<boolean | null> {
    const name = sessionName(session);
    const hosted = this.#hosted;
    const confirmed =
      session.kind === 'device'
        ? await confirmRevokeDevice(session)
        : await confirmDialog(localizedText('sync.access.removeBody'), {
            title: localizedText('sync.access.removeTitle', { deviceName: name }),
            kind: 'warning',
            confirmLabelKey: 'sync.access.removeConfirm',
          });
    if (!confirmed) return null;
    try {
      await this.#overSession(() =>
        hosted ? hosted.revokeSession(session.id) : removeAccess(session.id),
      );
      return true;
    } catch (error) {
      console.warn('[pairing] could not remove access:', pairingErrorKind(error));
      return false;
    }
  }

  /** The screen went away: no timer outlives it. */
  dispose(): void {
    this.#endInvite();
    if (this.#copiedTimer) clearTimeout(this.#copiedTimer);
  }
}
