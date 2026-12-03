import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

import { newestNotesTag, resolveRelease } from './release-version.mjs';

const goodNotes = readFileSync(new URL('../release-notes/v2.0.5.md', import.meta.url), 'utf8');
const names = ['README.md', 'v1.9.4.md', 'v2.0.5.md', 'v2.0.10.md'];
const shipped = ['v1.9.4', 'v2.0.5', 'v2.0.5-1'];

function resolve(overrides = {}) {
  return resolveRelease({
    notesNames: names,
    readNotes: () => goodNotes,
    remoteTags: shipped,
    ...overrides,
  });
}

describe('release-version', () => {
  it('orders versions as numbers, not text', () => {
    expect(newestNotesTag(names)).toBe('v2.0.10');
    expect(newestNotesTag(['README.md'])).toBe('');
  });

  it('builds the one release-notes version that has no tag', () => {
    expect(resolve()).toMatchObject({ tag: 'v2.0.10', version: '2.0.10', problems: [] });
  });

  it('refuses when every version is tagged: a shipped version cannot ship again', () => {
    const { problems } = resolve({ remoteTags: [...shipped, 'v2.0.10'] });
    expect(problems.join('\n')).toMatch(/already tagged, so there is nothing to ship/);
  });

  it('refuses two untagged versions instead of guessing', () => {
    const { problems } = resolve({ notesNames: [...names, 'v2.0.11.md'] });
    expect(problems.join('\n')).toMatch(/v2\.0\.10, v2\.0\.11/);
  });

  it('refuses a version older than the newest shipped one', () => {
    const { problems } = resolve({ notesNames: ['v2.0.4.md', 'v2.0.5.md'] });
    expect(problems.join('\n')).toMatch(/v2\.0\.4 is not newer than the shipped v2\.0\.5/);
  });

  it('refuses a RELEASE_TAG set by hand on a main pipeline', () => {
    const { problems } = resolve({ overrideTag: 'v9.9.9' });
    expect(problems.join('\n')).toMatch(/RELEASE_TAG=v9\.9\.9 was set/);
  });

  it('refuses store copy that fails the release-notes rules', () => {
    const { problems } = resolve({ readNotes: () => '# v2.0.10\n\n' });
    expect(problems.length).toBeGreaterThan(0);
  });

  it('builds a prerelease tag from the tag, with no notes and no tag lookup', () => {
    const result = resolve({
      commitTag: 'v2.0.10-1',
      readNotes: () => {
        throw new Error('read');
      },
      remoteTags: undefined,
    });
    expect(result).toMatchObject({ tag: 'v2.0.10-1', version: '2.0.10-1', problems: [] });
  });
});
