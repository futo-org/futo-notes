// A webview that refuses the rules module (a CSP it cannot honor) must leave the
// shell able to mount: importing `$lib/rules` cannot throw, the failure is kept for
// main.ts to report, and a rule called later names the cause.

import { describe, expect, it, vi } from 'vitest';

vi.mock('./rules-wasm/bytes.js', () => ({ default: btoa('not a wasm module') }));
vi.spyOn(console, 'error').mockImplementation(() => {});

describe('a rules module that fails to load', () => {
  it('still imports, records why, and names the cause when a rule is called', async () => {
    const rules = await import('$lib/rules');
    expect(rules.rulesLoadError).toBeInstanceOf(Error);
    expect(rules.MAX_TITLE_LENGTH).toBe(0);
    expect(rules.IMAGE_EXTENSIONS).toEqual([]);
    expect(() => rules.validateTitle('a')).toThrow('the note rules are unavailable');
  });
});
