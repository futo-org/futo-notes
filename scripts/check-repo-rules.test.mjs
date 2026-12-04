import { describe, expect, it } from 'vitest';

import { checkFiles } from './check-repo-rules.mjs';

const run = (files) =>
  checkFiles(Object.keys(files), (f) => files[f]).map((v) => `${v.rule.id} ${v.file}:${v.line}`);

describe('check-repo-rules', () => {
  it('flags pre-runes Svelte idioms in src and packages', () => {
    expect(
      run({
        'src/a.ts': "import { writable } from 'svelte/store';",
        'src/B.svelte':
          '<script>\nconst d = createEventDispatcher();\n</script>\n<button on:click={go}>x</button>',
        'src/C.svelte': '<button onclick={go}>x</button>',
        'src/d.ts': "const load = () => import('svelte/store');",
      }),
    ).toEqual([
      'svelte5-runes-only src/a.ts:1',
      'svelte5-runes-only src/B.svelte:2',
      'svelte5-runes-only src/B.svelte:4',
      'svelte5-runes-only src/d.ts:1',
    ]);
  });

  it('flags docs/plan citations outside docs/', () => {
    expect(
      run({
        'scripts/x.mjs': '// see docs/plan/foo.md',
        'docs/adr/0001.md': 'docs/plan/foo.md',
        'docs/plan/foo.md': 'docs/plan/bar.md',
      }),
    ).toEqual(['no-plan-citations scripts/x.mjs:1']);
  });

  it('flags literal exotic whitespace in source but accepts escapes', () => {
    expect(
      run({ 'src/a.ts': 'const nel = "\u0085";', 'src/b.ts': 'const nel = "\\u0085";' }),
    ).toEqual(['literal-invisible-characters src/a.ts:1']);
  });

  it('lets the editor spec keep its baseline Gap notes but not add one', () => {
    const gap = '> **Gap:** x\n';
    expect(
      run({
        'docs/spec/editor/desktop/tags.md': gap,
        'docs/spec/editor/desktop/paste.md': gap + gap,
        'docs/spec/editor.md': gap,
        'docs/spec/sync.md': gap,
      }),
    ).toEqual([
      'editor-spec-gap-ratchet docs/spec/editor/desktop/paste.md:2',
      'editor-spec-gap-ratchet docs/spec/editor.md:1',
    ]);
  });
});
