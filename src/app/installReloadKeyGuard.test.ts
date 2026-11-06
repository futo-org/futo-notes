// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { installReloadKeyGuard } from './installReloadKeyGuard';

const platformState = vi.hoisted(() => ({ isTauri: true }));
vi.mock('$lib/platform', async (importOriginal) => {
  const mod = await importOriginal<typeof import('$lib/platform')>();
  return {
    ...mod,
    get isTauri() {
      return platformState.isTauri;
    },
  };
});

let stop: (() => void) | null = null;

afterEach(() => {
  stop?.();
  stop = null;
  platformState.isTauri = true;
});

function press(init: KeyboardEventInit): boolean {
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init });
  document.body.dispatchEvent(event);
  return event.defaultPrevented;
}

describe('the reload keys', () => {
  it('do nothing in the desktop app', () => {
    stop = installReloadKeyGuard();
    expect(press({ key: 'F5' })).toBe(true);
    expect(press({ key: 'F5', ctrlKey: true })).toBe(true);
    expect(press({ key: 'r', ctrlKey: true })).toBe(true);
    expect(press({ key: 'R', ctrlKey: true, shiftKey: true })).toBe(true);
    expect(press({ key: 'r', metaKey: true })).toBe(true);
    expect(press({ key: 'BrowserRefresh' })).toBe(true);
  });

  it('do nothing on a non-Latin layout, where R types another letter', () => {
    stop = installReloadKeyGuard();
    expect(press({ key: 'к', keyCode: 82, ctrlKey: true })).toBe(true);
  });

  it('leave typing and other chords alone', () => {
    stop = installReloadKeyGuard();
    expect(press({ key: 'r' })).toBe(false);
    expect(press({ key: 'R', shiftKey: true })).toBe(false);
    expect(press({ key: 'r', ctrlKey: true, altKey: true })).toBe(false);
  });

  it('still reload in the browser dev server', () => {
    platformState.isTauri = false;
    stop = installReloadKeyGuard();
    expect(press({ key: 'F5' })).toBe(false);
  });
});
