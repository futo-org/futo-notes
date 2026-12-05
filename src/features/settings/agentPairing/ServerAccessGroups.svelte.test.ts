// @vitest-environment jsdom
//
// Agent pairing as the Sync settings show it, over a stand-in for the Tauri
// commands. Rust owns every rule (the sync crate's pairing tests); what is
// tested here is what each answer puts on screen, what each control and verb
// calls, and that the invite screen polls and stops.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

import { registeredVerbs } from '$app/puppet/puppetRegistry';
import type {
  AccessListOutput,
  AccessSessionOutput,
  InviteStatusOutput,
  ServerInfoOutput,
} from '$features/sync/syncContract.generated';

const commands = vi.hoisted(() => ({
  serverInfo: vi.fn(),
  pairingLinks: vi.fn(),
  createInvite: vi.fn(),
  inviteStatus: vi.fn(),
  cancelInvite: vi.fn(),
  accessList: vi.fn(),
  removeAccess: vi.fn(),
}));
const clipboard = vi.hoisted(() => ({ writeClipboardText: vi.fn(async () => {}) }));
const opened = vi.hoisted(() => ({ openExternalUrl: vi.fn() }));
const confirm = vi.hoisted(() => ({ confirmDialog: vi.fn(async () => true) }));

vi.mock('$lib/platform/tauri', () => ({
  ...commands,
  pairingErrorKind: (error: unknown) =>
    typeof error === 'object' && error !== null && 'kind' in error
      ? (error as { kind: string }).kind
      : null,
}));
vi.mock('$lib/platform', () => ({ getPlatformFS: async () => clipboard, isTauri: true }));
vi.mock('$lib/platform/openExternalUrl', () => opened);
vi.mock('$shared/dialogs/confirmDialog', () => confirm);
// The session recovery itself is syncServiceE2ee's (its own tests); here it signs in again and retries.
const session_ = vi.hoisted(() => ({ reauthenticated: 0 }));
vi.mock('$features/sync/syncServiceE2ee', () => ({
  withSelfHostedSession: async <T>(call: () => Promise<T>, lost: (error: unknown) => boolean) => {
    try {
      return await call();
    } catch (error) {
      if (!lost(error)) throw error;
      session_.reauthenticated += 1;
      return call();
    }
  },
}));

import ServerAccessGroups from './ServerAccessGroups.svelte';

const LINK = 'http://127.0.0.1:3121/pair/TOKEN#SECRET';
const LINKS = {
  cliInfoUrl: 'https://gitlab.futo.org/futo-notes/futo-notes/-/raw/main/apps/cli/README.md',
  serverUpdateUrl: 'https://gitlab.futo.org/futo-notes/futo-notes-server#updating',
  inviteMinutes: 30,
};

function session(overrides: Partial<AccessSessionOutput> = {}): AccessSessionOutput {
  return {
    id: 's-agent',
    kind: 'agent',
    access: 'write',
    deviceName: 'dots agent on jfedora',
    createdAt: new Date(Date.now() - 60_000).toISOString(),
    lastUsedAt: new Date(Date.now() - 60_000).toISOString(),
    expiresAt: '',
    ip: '203.0.113.24',
    userAgent: '',
    current: false,
    removable: true,
    ...overrides,
  };
}

function list(): AccessListOutput {
  return {
    sessions: [
      session({
        id: 's-me',
        kind: 'device',
        access: 'full',
        deviceName: 'jfedora',
        current: true,
        removable: false,
      }),
      session({ id: 's-old', kind: 'device', access: 'full', deviceName: null, removable: false }),
      session(),
    ],
    invites: [
      {
        id: 'i-1',
        access: 'read',
        createdAt: new Date().toISOString(),
        expiresAt: new Date(Date.now() + 12 * 60_000).toISOString(),
      },
    ],
    pairing: true,
  };
}

function info(overrides: Partial<ServerInfoOutput> = {}): ServerInfoOutput {
  return { version: '0.8.0', authMode: 'password', pairing: true, ...overrides };
}

const verbNames = () => registeredVerbs().map((verb) => verb.name);
const verb = (name: string) => {
  const found = registeredVerbs().find((candidate) => candidate.name === name);
  if (!found) throw new Error(`no verb ${name}; have ${verbNames().join(', ')}`);
  return found;
};

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) await Promise.resolve();
  await tick();
  flushSync();
}

let target: HTMLDivElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement('div');
  document.body.appendChild(target);
  for (const command of Object.values(commands)) command.mockReset();
  commands.serverInfo.mockResolvedValue(info());
  commands.pairingLinks.mockResolvedValue(LINKS);
  commands.accessList.mockResolvedValue(list());
  commands.cancelInvite.mockResolvedValue({ kind: 'cancelled' } satisfies InviteStatusOutput);
  commands.removeAccess.mockResolvedValue(undefined);
  commands.inviteStatus.mockResolvedValue({ kind: 'pending' });
  commands.createInvite.mockImplementation(async (access: 'read' | 'write') => ({
    id: 'inv-1',
    link: LINK,
    access,
    createdAt: new Date().toISOString(),
    expiresAt: new Date(Date.now() + 30 * 60_000).toISOString(),
  }));
  clipboard.writeClipboardText.mockClear();
  opened.openExternalUrl.mockClear();
  confirm.confirmDialog.mockClear();
  hosted.revokeSession.mockReset();
  hosted.revokeSession.mockResolvedValue(undefined);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  document.body.innerHTML = '';
  vi.useRealTimers();
});

const hosted = {
  revokeSession: vi.fn(async (_sessionId: string) => {}),
  sessionRefused: vi.fn(),
};

async function render(onHosted = false): Promise<void> {
  app = mount(ServerAccessGroups, {
    target,
    props: { serverUrl: 'http://127.0.0.1:3121', ...(onHosted ? { hosted } : {}) },
  });
  await settle();
}

const text = () => document.body.textContent ?? '';
const button = (label: string) => {
  const found = [...document.querySelectorAll('button')].find((candidate) =>
    candidate.textContent?.includes(label),
  );
  if (!found) throw new Error(`no button ${label}`);
  return found;
};

describe('ServerAccessGroups: the Your server and Access rows', () => {
  it('shows the server version, the update link, the pair row and the access count', async () => {
    await render();
    expect(commands.serverInfo).toHaveBeenCalledWith('http://127.0.0.1:3121');
    expect(target.querySelector('[data-testid="server-version"]')?.textContent).toBe('0.8.0');
    expect(target.querySelector('[data-testid="access-count"]')?.textContent).toBe('4');
    expect(button('Pair a device or agent').disabled).toBe(false);

    button('How to update your server').click();
    expect(opened.openExternalUrl).toHaveBeenCalledWith(LINKS.serverUpdateUrl);
    expect(verbNames()).toEqual(
      expect.arrayContaining([
        'OpenServerUpdateInstructions',
        'OpenPairing',
        'OpenDevicesAndAccess',
      ]),
    );
  });

  it('says Unknown for a server that does not give its version', async () => {
    commands.serverInfo.mockResolvedValue(info({ version: '' }));
    await render();
    expect(target.querySelector('[data-testid="server-version"]')?.textContent).toBe('Unknown');
  });

  it('a server without pairing disables the pair row and says why', async () => {
    commands.serverInfo.mockResolvedValue(info({ version: '0.7.1', pairing: false }));
    await render();
    expect(button('Pair a device or agent').disabled).toBe(true);
    expect(text()).toContain('Your server needs updating before you can pair agents.');
    expect(text()).not.toContain('Devices & access');
    expect(commands.accessList).not.toHaveBeenCalled();
    expect(await verb('OpenPairing').run({})).toMatchObject({ status: 409 });
  });
});

describe('ServerAccessGroups: pairing', () => {
  it('creates a write invite by default and shows the prompt, then the agent that used it', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'setInterval', 'Date'] });
    await render();
    await verb('OpenPairing').run({});
    await settle();
    expect(document.querySelector('[data-access="write"]')?.getAttribute('aria-checked')).toBe(
      'true',
    );
    expect(text()).toContain('Works once. Expires in 30 minutes if unused.');

    await verb('CreateInvite').run({});
    await settle();
    expect(commands.createInvite).toHaveBeenCalledWith('write');
    const prompt = document.querySelector('[data-testid="invite-prompt"]')?.textContent ?? '';
    expect(prompt).toContain(LINK);
    expect(prompt).toContain(LINKS.cliInfoUrl);
    expect(prompt).toContain('expires in 30 minutes');
    expect(prompt).toContain('read and write access');
    expect(text()).toMatch(/Waiting for it to connect · 30:00/);

    await verb('CopyInvitePrompt').run({});
    await settle();
    expect(clipboard.writeClipboardText).toHaveBeenCalledWith(prompt);
    expect(text()).toContain('Copied');
    await vi.advanceTimersByTimeAsync(2_000);
    flushSync();
    expect(text()).toContain('Copy prompt');

    commands.inviteStatus.mockResolvedValue({ kind: 'used', session: session() });
    await vi.advanceTimersByTimeAsync(2_000);
    await settle();
    expect(commands.inviteStatus).toHaveBeenCalledWith('inv-1');
    expect(document.querySelector('.modal-title')?.textContent).toBe('Invite used');
    expect(text()).toContain('dots agent on jfedora connected');
    expect(text()).toContain('203.0.113.24');
    expect(text()).toContain('your server saw');

    // Polling stopped with the answer.
    const polls = commands.inviteStatus.mock.calls.length;
    await vi.advanceTimersByTimeAsync(6_000);
    expect(commands.inviteStatus.mock.calls.length).toBe(polls);

    // The confirmation's wait polls on real time.
    vi.useRealTimers();
    await verb('RemovePairedAccess').run({});
    await settle();
    expect(confirm.confirmDialog).toHaveBeenCalledWith(
      "It can't sync from now on. Notes it already downloaded stay on that machine.",
      expect.objectContaining({ title: 'Remove dots agent on jfedora?' }),
    );
    expect(commands.removeAccess).toHaveBeenCalledWith('s-agent');
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('a read invite says read-only, and leaving the screen does not cancel it', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'setInterval', 'Date'] });
    commands.inviteStatus.mockResolvedValue({ kind: 'pending' } satisfies InviteStatusOutput);
    await render();
    await verb('OpenPairing').run({});
    await settle();
    await verb('ChooseInviteAccess').run({ access: 'read' });
    await verb('CreateInvite').run({});
    await settle();
    expect(commands.createInvite).toHaveBeenCalledWith('read');
    expect(document.querySelector('[data-testid="invite-prompt"]')?.textContent).toContain(
      'read-only access',
    );

    await verb('DismissDialog').run({});
    await settle();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(commands.cancelInvite).not.toHaveBeenCalled();
    const polls = commands.inviteStatus.mock.calls.length;
    await vi.advanceTimersByTimeAsync(6_000);
    expect(commands.inviteStatus.mock.calls.length).toBe(polls);
  });

  it('an expired invite offers a new one; Cancel invite cancels it', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'setInterval', 'Date'] });
    commands.inviteStatus.mockResolvedValue({ kind: 'expired' });
    await render();
    await verb('OpenPairing').run({});
    await verb('CreateInvite').run({});
    await settle();
    await vi.advanceTimersByTimeAsync(2_000);
    await settle();
    expect(text()).toContain('Invite expired');
    expect(text()).toContain('This invite expired');
    await verb('MakeNewInvite').run({});
    await settle();
    expect(verbNames()).toContain('CreateInvite');

    commands.inviteStatus.mockResolvedValue({ kind: 'pending' });
    await verb('CreateInvite').run({});
    await settle();
    await verb('CancelInvite').run({});
    await settle();
    expect(commands.cancelInvite).toHaveBeenCalledWith('inv-1');
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });

  it('Cancel invite shows an invite already used, and keeps the screen on error', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'setInterval', 'Date'] });
    await render();
    await verb('OpenPairing').run({});
    await verb('CreateInvite').run({});
    await settle();

    commands.cancelInvite.mockRejectedValueOnce({ kind: 'network', reason: 'offline' });
    await verb('CancelInvite').run({});
    await settle();
    expect(document.querySelector('[data-testid="invite-prompt"]')).not.toBeNull();
    expect(text()).toContain("Couldn't reach your server.");

    commands.cancelInvite.mockResolvedValueOnce({
      kind: 'used',
      session: session(),
    } satisfies InviteStatusOutput);
    await verb('CancelInvite').run({});
    await settle();
    expect(document.querySelector('[data-testid="invite-prompt"]')).toBeNull();
    expect(text()).toContain('dots agent on jfedora');
    expect(verbNames()).toContain('RemovePairedAccess');
  });

  it('a server that turns out too old when creating closes the flow and shows the notice', async () => {
    commands.createInvite.mockRejectedValue({ kind: 'serverTooOld' });
    await render();
    await verb('OpenPairing').run({});
    await verb('CreateInvite').run({});
    await settle();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(text()).toContain('Your server needs updating before you can pair agents.');
  });

  it('an expired app session is renewed and the invite still made', async () => {
    commands.createInvite.mockRejectedValueOnce({ kind: 'accessRemoved' });
    const before = session_.reauthenticated;
    await render();
    await verb('OpenPairing').run({});
    await verb('CreateInvite').run({});
    await settle();
    expect(session_.reauthenticated).toBe(before + 1);
    expect(commands.createInvite).toHaveBeenCalledTimes(2);
    expect(document.querySelector('[data-testid="invite-prompt"]')?.textContent).toContain(LINK);
  });

  it('a network failure stays on the choice with a message', async () => {
    commands.createInvite.mockRejectedValue({ kind: 'network', reason: 'offline' });
    await render();
    await verb('OpenPairing').run({});
    await verb('CreateInvite').run({});
    await settle();
    expect(text()).toContain("Couldn't reach your server.");
    expect(verbNames()).toContain('CreateInvite');
  });
});

describe('ServerAccessGroups: Devices & access', () => {
  it('Devices & access lists devices, agents and unused invites, and removes an agent', async () => {
    await render();
    await verb('OpenDevicesAndAccess').run({});
    await settle();
    const devices = document.querySelector('[data-testid="devices-list"]')?.textContent ?? '';
    expect(devices).toContain('jfedora');
    expect(devices).toContain('This device');
    expect(devices).toContain('Unnamed device');
    const agents = document.querySelector('[data-testid="agents-list"]')?.textContent ?? '';
    expect(agents).toContain('dots agent on jfedora');
    expect(agents).toContain('Read and write · all notes · Last used: 1 minute ago');
    expect(document.querySelector('[data-testid="invites-list"]')?.textContent).toContain(
      'Invite · Read all notes',
    );
    expect(document.querySelector('[data-testid="invites-list"]')?.textContent).toContain(
      'Expires in 12 minutes',
    );
    // Devices have no remove in v1: only agents open.
    expect(document.querySelectorAll('[data-agent-session-id]')).toHaveLength(1);

    expect(await verb('OpenAgent').run({ sessionId: 'nope' })).toMatchObject({ status: 404 });
    await verb('CancelUnusedInvite').run({ index: 0 });
    expect(commands.cancelInvite).toHaveBeenCalledWith('i-1');

    await verb('OpenAgent').run({ name: 'dots agent on jfedora' });
    await settle();
    expect(document.querySelector('[data-testid="agent-ip"]')?.textContent).toBe('203.0.113.24');

    await verb('RemoveAgentAccess').run({});
    await settle();
    expect(commands.removeAccess).toHaveBeenCalledWith('s-agent');
    expect(verbNames()).toContain('CloseDevicesAndAccess');
  });

  it('a failed list offers a retry', async () => {
    await render();
    commands.accessList.mockRejectedValueOnce({ kind: 'network', reason: 'offline' });
    await verb('OpenDevicesAndAccess').run({});
    await settle();
    expect(text()).toContain("Couldn't load devices and access.");
    await verb('RetryAccessList').run({});
    await settle();
    expect(document.querySelector('[data-testid="agents-list"]')).not.toBeNull();
  });
});

describe('ServerAccessGroups: on a hosted account', () => {
  /** What the hosted server serves: this device and another are removable. */
  function hostedList(): AccessListOutput {
    return {
      sessions: [
        session({ id: 's-me', kind: 'device', deviceName: 'jfedora', current: true }),
        session({ id: 's-phone', kind: 'device', deviceName: null, userAgent: 'okhttp' }),
        session(),
      ],
      invites: [],
      pairing: true,
    };
  }

  it('has no Your server group, and removes a device through the hosted revoke', async () => {
    commands.accessList.mockResolvedValue(hostedList());
    await render(true);
    expect(target.querySelector('[data-testid="server-info-group"]')).toBeNull();
    expect(verbNames()).not.toContain('OpenServerUpdateInstructions');
    await verb('OpenDevicesAndAccess').run({});
    await settle();
    const devices = document.querySelector('[data-testid="devices-list"]')?.textContent ?? '';
    expect(devices).toContain('okhttp');
    expect(document.querySelectorAll('[data-device-session-id]')).toHaveLength(2);

    expect(await verb('RemoveDevice').run({ sessionId: 'nobody' })).toMatchObject({ status: 404 });
    await verb('RemoveDevice').run({ sessionId: 's-phone' });
    await settle();
    expect(hosted.revokeSession).toHaveBeenCalledWith('s-phone');
    expect(commands.removeAccess).not.toHaveBeenCalled();
  });

  it('removes an agent through the hosted revoke too', async () => {
    commands.accessList.mockResolvedValue(hostedList());
    await render(true);
    await verb('OpenDevicesAndAccess').run({});
    await settle();
    await verb('OpenAgent').run({ name: 'dots agent on jfedora' });
    await verb('RemoveAgentAccess').run({});
    await settle();
    expect(hosted.revokeSession).toHaveBeenCalledWith('s-agent');
    expect(commands.removeAccess).not.toHaveBeenCalled();
  });

  it('a refused hosted session says sign in again and is never retried', async () => {
    commands.createInvite.mockRejectedValue({ kind: 'signInAgain' });
    const before = session_.reauthenticated;
    await render(true);
    await verb('OpenPairing').run({});
    await verb('CreateInvite').run({});
    await settle();
    expect(commands.createInvite).toHaveBeenCalledTimes(1);
    expect(session_.reauthenticated).toBe(before);
    expect(text()).toContain('Log in with FUTO again');
    expect(hosted.sessionRefused).toHaveBeenCalled();
  });

  it('on hosted, a server from before pairing keeps Devices & access and drops the pair row', async () => {
    commands.serverInfo.mockResolvedValue(info({ pairing: false }));
    commands.accessList.mockResolvedValue({ ...hostedList(), pairing: false });
    await render(true);
    expect(text()).not.toContain('Pair a device or agent');
    expect(text()).not.toContain('needs updating');
    await verb('OpenDevicesAndAccess').run({});
    await settle();
    expect(document.querySelector('[data-testid="devices-list"]')).not.toBeNull();
    expect(document.querySelector('[data-testid="invites-list"]')).toBeNull();
  });

  it('on hosted, pairing is offered whatever GET / says while the access list allows it', async () => {
    commands.serverInfo.mockResolvedValue(info({ pairing: false }));
    commands.accessList.mockResolvedValue(hostedList());
    await render(true);
    expect(text()).toContain('Pair a device or agent');
  });
});
