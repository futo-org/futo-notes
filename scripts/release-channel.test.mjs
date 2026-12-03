import { describe, it, expect } from 'vitest';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';

import { readGitlabCiSource } from './lib/gitlab-ci.mjs';

import { newestNotesTag } from './release-version.mjs';

/**
 * Channel-safety conformance guard for the desktop updater.
 *
 * The updater endpoint is GitLab's `permalink/latest`, which resolves by release
 * DATE: if `release:` ever published a prerelease, stable clients would be
 * served that prerelease's latest.json. `release:` now runs only in a release
 * pipeline on main (.release-rules), never on a tag, and builds the version
 * scripts/release-version.mjs reads from the newest release-notes file. So the
 * guarantee rests on three things this file pins: the job's rules, the rules
 * themselves, and which file names the resolver accepts as a version.
 */
const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const CI = readGitlabCiSource(ROOT);

function block(name) {
  const start = CI.split('\n').findIndex((line) => line === `${name}:`);
  if (start === -1) throw new Error(`could not find ${name}: in the CI config`);
  const lines = CI.split('\n').slice(start + 1);
  const end = lines.findIndex((line) => /^\S/.test(line));
  return lines.slice(0, end === -1 ? undefined : end).join('\n');
}

describe('release: channel gate', () => {
  it('runs only in release pipelines on the default branch', () => {
    const job = block('release');
    expect(job).toContain('    - !reference [.release-rules, rules]');
    expect(job).not.toContain('$CI_COMMIT_TAG');
    const ifs = [...block('.release-rules').matchAll(/- if: (.*)$/gm)].map((m) => m[1]);
    expect(ifs.length).toBeGreaterThan(0);
    for (const rule of ifs) expect(rule).toContain('$CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH');
  });

  it('publishes stable semver versions', () => {
    for (const tag of ['v1.6.0', 'v0.0.1', 'v10.20.30', 'v2.0.0']) {
      expect(newestNotesTag([`${tag}.md`]), `${tag} should publish`).toBe(tag);
    }
  });

  it('NEVER takes a prerelease or malformed name as a version', () => {
    for (const name of [
      'v1.6.0-rc.1',
      'v1.6.0-nightly',
      'v1.6.0-beta.2',
      'v1.6.0+meta',
      'v1.6',
      'v1.6.0.0',
      '1.6.0',
      'vfoo',
      'release-1.6.0',
    ]) {
      expect(newestNotesTag([`${name}.md`]), `${name} must NOT publish`).toBe('');
    }
  });
});
