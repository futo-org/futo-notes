import { describe, expect, it, vi } from 'vitest';

import { installDevConsoleForwarding } from './installDevConsoleForwarding';

function fakeConsole(): Pick<Console, 'log' | 'info' | 'warn' | 'error' | 'debug'> {
  return { log: vi.fn(), info: vi.fn(), warn: vi.fn(), error: vi.fn(), debug: vi.fn() };
}

function install(writeLines: (lines: string[]) => Promise<void>) {
  const console = fakeConsole();
  const originals = { ...console };
  const events = new EventTarget();
  installDevConsoleForwarding({ console, events, writeLines });
  return { console, originals, events };
}

describe('installDevConsoleForwarding', () => {
  it('still prints to the console and forwards each line in order, tagged with its level', async () => {
    const writeLines = vi.fn(async (_lines: string[]) => {});
    const { console, originals } = install(writeLines);

    console.log('hello', { count: 2 });
    console.error(new Error('boom'));

    expect(originals.log).toHaveBeenCalledWith('hello', { count: 2 });
    expect(writeLines).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(writeLines).toHaveBeenCalledTimes(1));
    const [lines] = writeLines.mock.calls[0];
    expect(lines[0]).toBe('log: hello {"count":2}');
    expect(lines[1]).toMatch(/^error: Error: boom\n/);
  });

  it('forwards uncaught errors and unhandled rejections', async () => {
    const writeLines = vi.fn(async (_lines: string[]) => {});
    const { events } = install(writeLines);

    events.dispatchEvent(Object.assign(new Event('error'), { error: 'thrown at startup' }));
    events.dispatchEvent(
      Object.assign(new Event('unhandledrejection'), { reason: 'nobody caught this' }),
    );

    await vi.waitFor(() =>
      expect(writeLines).toHaveBeenCalledWith([
        'uncaught: thrown at startup',
        'unhandled rejection: nobody caught this',
      ]),
    );
  });

  it('logs a value as it was when logged, not when the line is sent', async () => {
    const writeLines = vi.fn(async (_lines: string[]) => {});
    const { console } = install(writeLines);
    const state = { count: 1 };

    console.log('state', state);
    state.count = 2;

    await vi.waitFor(() => expect(writeLines).toHaveBeenCalledWith(['log: state {"count":1}']));
  });

  it('fills format directives and drops %c styling, as the console shows the line', async () => {
    const writeLines = vi.fn(async (_lines: string[]) => {});
    const { console } = install(writeLines);

    console.warn(
      '%c[svelte] state_proxy%c: %s at %d%%',
      'font-weight: bold',
      '',
      'count',
      3.7,
      'extra',
    );

    await vi.waitFor(() =>
      expect(writeLines).toHaveBeenCalledWith(['warn: [svelte] state_proxy: count at 3% extra']),
    );
  });

  it('formats what JSON cannot without throwing', async () => {
    const writeLines = vi.fn(async (_lines: string[]) => {});
    const { console } = install(writeLines);
    const circular: { self?: unknown } = {};
    circular.self = circular;

    console.log(circular, 10n, Object.create(null));

    await vi.waitFor(() => expect(writeLines).toHaveBeenCalledWith(['log: [object Object] 10 {}']));
  });

  it('stops for good after a failed send, without logging through itself', async () => {
    const writeLines = vi.fn(async (_lines: string[]) => {
      throw new Error('no such command');
    });
    const { console, originals } = install(writeLines);

    console.log('first');
    await vi.waitFor(() => expect(originals.warn).toHaveBeenCalledTimes(1));
    console.log('second');
    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(writeLines).toHaveBeenCalledTimes(1);
  });
});
