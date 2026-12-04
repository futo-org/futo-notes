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
    for (const m of text.matchAll(/^([A-Za-z0-9:._-]+):\n((?:[ \t#].*\n|\n)*)/gm))
      blocks.set(m[1], m[2]);
  }
  return blocks;
}

describe('release:gate', () => {
  it('needs every test job that runs in release pipelines', () => {
    const blocks = jobBlocks();
    const needs = new Set(
      [...blocks.get('release:gate').matchAll(/^\s+- (?:job: )?["']?([\w:.-]+)["']?\s*$/gm)].map(
        (m) => m[1],
      ),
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
});
