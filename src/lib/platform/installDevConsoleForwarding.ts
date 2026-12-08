import { isTauri } from './index';

type ForwardedConsole = Pick<Console, 'log' | 'info' | 'warn' | 'error' | 'debug'>;

interface UncaughtErrorEvents {
  addEventListener(type: 'error', listener: (event: ErrorEvent) => void): void;
  addEventListener(
    type: 'unhandledrejection',
    listener: (event: PromiseRejectionEvent) => void,
  ): void;
}

interface DevConsoleForwarding {
  console: ForwardedConsole;
  events: UncaughtErrorEvents;
  writeLines: (lines: string[]) => Promise<void>;
}

const FORWARDED_LEVELS = ['log', 'info', 'warn', 'error', 'debug'] as const;

function formatConsoleValue(value: unknown): string {
  try {
    if (typeof value === 'string') return value;
    if (value instanceof Error) {
      const header = String(value);
      const stack = value.stack ?? '';
      return stack.includes(header) ? stack : `${header}\n${stack}`.trimEnd();
    }
    return JSON.stringify(value) ?? String(value);
  } catch {
    try {
      return String(value);
    } catch {
      return '[unprintable value]';
    }
  }
}

// `%d`/`%i` and `%f` convert as the console does: `%d` of 3.7 shows 3.
function formatNumberDirective(directive: string, value: unknown): string {
  try {
    const text = String(value);
    return String(directive === '%f' ? Number.parseFloat(text) : Number.parseInt(text, 10));
  } catch {
    return 'NaN';
  }
}

// Fills a leading format string's directives the way the console does, so `%c` (Svelte's dev
// warnings style their prefix with it) leaves neither the directive nor its CSS in the line.
function formatConsoleLine(values: unknown[]): string {
  const [first, ...rest] = values;
  if (typeof first !== 'string') return values.map(formatConsoleValue).join(' ');
  let nextValueIndex = 0;
  const text = first.replace(/%[sdifoOc%]/g, (directive) => {
    if (directive === '%%') return '%';
    if (nextValueIndex >= rest.length) return directive;
    const value = rest[nextValueIndex];
    nextValueIndex += 1;
    if (directive === '%c') return '';
    if (directive === '%d' || directive === '%i' || directive === '%f') {
      return formatNumberDirective(directive, value);
    }
    return formatConsoleValue(value);
  });
  return [text, ...rest.slice(nextValueIndex).map(formatConsoleValue)].join(' ');
}

/**
 * Copies every console line and uncaught error to `writeLines` as well as the console, so a dev
 * build's webview output lands in `just desktop-logs`. A line is formatted when it is logged, as
 * the debug bridge's own console capture already does, and sent on the next task, one send at a
 * time, in order. The first failed send stops forwarding for good: whatever it logs about the
 * failure must not come back here.
 */
export function installDevConsoleForwarding({
  console: target,
  events,
  writeLines,
}: DevConsoleForwarding): void {
  const warnUnforwarded = target.warn.bind(target);
  let pendingLines: string[] = [];
  let isSending = false;
  let hasStopped = false;

  async function sendPendingLines(): Promise<void> {
    while (pendingLines.length > 0 && !hasStopped) {
      const lines = pendingLines;
      pendingLines = [];
      try {
        await writeLines(lines);
      } catch (error) {
        hasStopped = true;
        warnUnforwarded(
          '[dev console forwarding] stopped; later lines stay in this console',
          error,
        );
      }
    }
    isSending = false;
  }

  function forwardLine(level: string, values: unknown[]): void {
    if (hasStopped) return;
    pendingLines.push(`${level}: ${formatConsoleLine(values)}`);
    if (isSending) return;
    isSending = true;
    setTimeout(() => void sendPendingLines(), 0);
  }

  for (const level of FORWARDED_LEVELS) {
    const original = target[level].bind(target);
    target[level] = (...values: unknown[]): void => {
      original(...values);
      forwardLine(level, values);
    };
  }
  events.addEventListener('error', (event) =>
    forwardLine('uncaught', [event.error ?? event.message]),
  );
  events.addEventListener('unhandledrejection', (event) =>
    forwardLine('unhandled rejection', [event.reason]),
  );
}

function writeDevConsoleLines(lines: string[]): Promise<void> {
  return import('./tauri/invoke').then(({ invoke }) => invoke<void>('dev_console_log', { lines }));
}

// Runs on import: main.ts imports this first, so it is in place before any other module evaluates
// and sees one that throws, unless that module is one the send loads too (`./tauri/invoke` and the
// editor package it imports). Only `just tauri-dev --log` sets VITE_DEV_LOG (dev_log_file.rs reads
// it too). The gate is compile-time, so a release bundle keeps none of this.
if (import.meta.env.DEV && import.meta.env.VITE_DEV_LOG === '1' && isTauri) {
  installDevConsoleForwarding({ console, events: window, writeLines: writeDevConsoleLines });
}
