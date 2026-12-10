// Every test job that can run in a release pipeline must block publication:
// with DAG `needs`, a failed test job missing from release:gate.needs does not
// stop the publish (this nearly shipped v1.4.0 twice).
import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';

const ROOT = path.resolve(import.meta.dirname, '..');
const NON_BLOCKING_BY_DESIGN = new Set(['test:audit', 'test:puppet-gates']);

function jobBlocks() {
  const files = [
    '.gitlab-ci.yml',
    ...fs
      .readdirSync(path.join(ROOT, 'ci'))
      .filter((f) => f.endsWith('.yml'))
      .map((f) => `ci/${f}`),
  ];
  const blocks = new Map();
  for (const file of files) {
    const text = fs.readFileSync(path.join(ROOT, file), 'utf8');
    for (const m of text.matchAll(/^([A-Za-z0-9:._-]+):[ \t]*(?:#.*)?\n((?:[ \t#].*\n|\n)*)/gm))
      blocks.set(m[1], m[2]);
  }
  return blocks;
}

// allow_failure on a needed job (its own or inherited through `extends`) lets a red job
// satisfy the gate, which is the same as leaving it out of the needs. A rule-level
// allow_failure (a manual run on main) does not apply to the release pipeline's rule.
function allowsFailure(blocks, job, seen = new Set()) {
  const block = blocks.get(job);
  if (!block || seen.has(job)) return false;
  seen.add(job);
  const own = /^ {2}allow_failure:[ \t]*([^#\n]*)/m.exec(block); // job level, not a rule's
  if (own) return own[1].trim() !== 'false';
  const ext = /^\s+extends:\s*(?:\[([^\]]*)\]|["']?([\w:.-]+)["']?)\s*$/m.exec(block);
  const parents = ext
    ? (ext[1] ?? ext[2]).split(',').map((name) => name.trim().replace(/["']/g, ''))
    : [...block.matchAll(/^\s+extends:\s*\n((?:\s+- .*\n?)+)/gm)].flatMap((m) =>
        [...m[1].matchAll(/- ["']?([\w:.-]+)/g)].map((x) => x[1]),
      );
  return parents.some((parent) => allowsFailure(blocks, parent, seen));
}

describe('release:gate', () => {
  it('needs every test job that runs in release pipelines', () => {
    const blocks = jobBlocks();
    const needs = new Set(
      [
        ...blocks
          .get('release:gate')
          .matchAll(/^\s+- (?:job: )?["']?([\w:.-]+)["']?\s*(?:#.*)?$/gm),
      ].map((m) => m[1]),
    );
    const missing = [...blocks.keys()].filter(
      (job) =>
        (job === 'test' || job.startsWith('test:')) &&
        !NON_BLOCKING_BY_DESIGN.has(job) &&
        !blocks.get(job).includes('.not-release-rules') &&
        !needs.has(job),
    );
    expect(missing, 'add these to release:gate.needs in ci/publish.yml').toEqual([]);
  });

  it('needs no job that is allowed to fail', () => {
    const blocks = jobBlocks();
    const needs = [
      ...blocks.get('release:gate').matchAll(/^\s+- (?:job: )?["']?([\w:.-]+)["']?\s*(?:#.*)?$/gm),
    ].map((m) => m[1]);
    expect(
      needs.filter((job) => allowsFailure(blocks, job)),
      'a needed job with allow_failure cannot block publication',
    ).toEqual([]);
  });

  it('sees allow_failure on the job and through extends', () => {
    const blocks = new Map([
      ['.soft', '  allow_failure: true\n'],
      ['test:a', '  extends: .soft\n  script: [x]\n'],
      ['test:b', '  extends: [.base, .soft]\n'],
      ['test:c', '  extends: .soft\n  allow_failure: false\n'],
      ['test:d', '  allow_failure:\n    exit_codes: [3]\n'],
      ['test:e', '  script: [x]\n'],
      [
        'test:f',
        '  rules:\n    - if: $CI_COMMIT_TAG\n    - when: manual\n      allow_failure: true\n',
      ],
    ]);
    expect(
      ['test:a', 'test:b', 'test:c', 'test:d', 'test:e', 'test:f'].filter((j) =>
        allowsFailure(blocks, j),
      ),
    ).toEqual(['test:a', 'test:b', 'test:d']);
  });
});
