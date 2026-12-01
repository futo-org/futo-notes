// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const { getPlatformFS } = vi.hoisted(() => ({ getPlatformFS: vi.fn() }));
vi.mock('$lib/platform', () => ({ getPlatformFS, isTauri: false }));

import {
  clearVaultImageUrlCache,
  requestVaultImageUrl,
  resolveVaultImageSrc,
  setVaultImageUrlResolver,
} from './vaultImageSrc';
import {
  installVaultImageUrlResolver,
  uninstallVaultImageUrlResolver,
} from './vaultImageUrlResolver';

beforeEach(() => {
  clearVaultImageUrlCache();
  setVaultImageUrlResolver(null);
  getPlatformFS.mockReset();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('installVaultImageUrlResolver', () => {
  it('installs the platform getImageReferenceUrl, so a rendered reference resolves per file', async () => {
    getPlatformFS.mockResolvedValue({
      getImageReferenceUrl: vi.fn().mockResolvedValue('asset://vault/pic.png'),
    });

    installVaultImageUrlResolver();

    requestVaultImageUrl('pic.png');
    await vi.waitFor(() => expect(resolveVaultImageSrc('pic.png')).toBe('asset://vault/pic.png'));
  });

  /* The editor mounts with the restored tab before bootstrap has resolved the platform: a
   * resolver installed then has to resolve once the platform is there. */
  it('installed before the platform FS is ready, resolves once it is', async () => {
    let platformReady: (fs: { getImageReferenceUrl: () => Promise<string> }) => void = () => {};
    getPlatformFS.mockReturnValue(new Promise((resolve) => (platformReady = resolve)));

    installVaultImageUrlResolver();
    const resolved = requestVaultImageUrl('pic.png');
    platformReady({ getImageReferenceUrl: vi.fn().mockResolvedValue('asset://vault/pic.png') });

    expect(await resolved).toBe(true);
    expect(resolveVaultImageSrc('pic.png')).toBe('asset://vault/pic.png');
  });

  it('uninstalls the resolver it installed', () => {
    const getImageReferenceUrl = vi.fn().mockResolvedValue('asset://vault/pic.png');
    getPlatformFS.mockResolvedValue({ getImageReferenceUrl });
    installVaultImageUrlResolver();

    uninstallVaultImageUrlResolver();

    requestVaultImageUrl('pic.png');
    expect(getImageReferenceUrl).not.toHaveBeenCalled();
  });
});
