// The page's note rules are the Rust ones, run as wasm (`crates/futo-notes-rules-wasm`).
// The Rust goldens prove the rules; this drives the same reviewed goldens through the
// page's binding, so a marshaling slip (an issue list's JSON, a sibling array, a
// UTF-16 ↔ UTF-8 crossing) fails here.

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

import * as rules from '$lib/rules';

interface Group {
  op: string;
  cases: { input: unknown; expected: unknown }[];
}

const groups = (name: string): Group[] =>
  JSON.parse(
    readFileSync(
      join(dirname(fileURLToPath(import.meta.url)), `../../tests/conformance/${name}.json`),
      'utf8',
    ),
  ).groups;

const kinds = (issues: rules.FilenameIssue[]) => issues.map((i) => i.kind);

/** The ops the page calls, keyed by the fixtures' op names. */
const OPS: Record<string, (input: never) => unknown> = {
  sanitizeTitle: (s: string) => rules.sanitizeFilename(s),
  validateTitle: (s: string) => kinds(rules.validateTitle(s)),
  validateFolderName: (s: string) => kinds(rules.validateFolderName(s)),
  hasCaseInsensitiveSiblingCollision: (i: { name: string; siblings: string[] }) =>
    rules.hasCaseInsensitiveSiblingCollision(i.name, new Set(i.siblings)),
  isValidTagName: (s: string) => rules.isValidTagName(s),
  normalizeTagName: (s: string) => rules.normalizeTagName(s),
  // `noteTags` is the list form of `extract_tags`: the same tags without their `#`.
  extractTags: (s: string) => rules.noteTags(s).map((t) => `#${t}`),
  isImageFilename: (s: string) => rules.isImageFilename(s),
  imageExtensions: () => [...rules.IMAGE_EXTENSIONS],
  makePreview: (s: string) => rules.makePreview(s),
};

describe('the page binding answers the reviewed goldens', () => {
  for (const file of ['filename', 'tags', 'image', 'preview']) {
    for (const group of groups(file)) {
      const op = OPS[group.op];
      if (!op) continue;
      it(`${file}: ${group.op}`, () => {
        for (const c of group.cases) {
          expect(op(c.input as never), JSON.stringify(c.input)).toEqual(c.expected);
        }
      });
    }
  }

  it('carries a validation message with each issue', () => {
    expect(rules.validateTitle('a/b')).toEqual([
      { kind: 'forbidden_chars', message: expect.stringMatching(/\S/) },
    ]);
  });

  it('strips exactly the forbidden characters while typing', () => {
    expect(rules.stripForbiddenTitleCharacters('a/b:c\u0085d‍e')).toBe('abcd‍e');
  });
});
