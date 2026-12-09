// Every main push ships a TestFlight build, and the push that adds a
// release-notes file is a release pipeline that waits at `ship`. These tests
// evaluate job rules the way GitLab does — first matching rule wins — for a
// main push, a release push, a UI-started main pipeline and a tag.
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { CORE_SCHEMA, defineSequenceTag, load } from 'js-yaml';
import { describe, expect, it } from 'vitest';

import { gitlabCiPaths } from './lib/gitlab-ci.mjs';

const ROOT = resolve(fileURLToPath(new URL('.', import.meta.url)), '..');

const schema = CORE_SCHEMA.withTags(
  defineSequenceTag('!reference', {
    create: () => ({ reference: [] }),
    addItem: (carrier, item) => void carrier.reference.push(item),
    identify: () => false,
  }),
);

const config = {};
for (const file of gitlabCiPaths(ROOT)) {
  Object.assign(config, load(readFileSync(join(ROOT, file), 'utf8'), { schema }));
}

function rulesOf(job) {
  if (job.rules) return job.rules;
  for (const parent of [job.extends ?? []].flat().reverse()) {
    const inherited = rulesOf(config[parent]);
    if (inherited) return inherited;
  }
  return undefined;
}

function resolveReference({ reference }) {
  return reference.slice(1).reduce((node, key) => node[key], config[reference[0]]);
}

function expand(rules) {
  if (rules.reference) return expand(resolveReference(rules));
  return rules.flatMap((rule) =>
    rule.reference
      ? expand(rule.reference.slice(1).reduce((node, key) => node[key], config[rule.reference[0]]))
      : [rule],
  );
}

// Just enough of GitLab's `rules:if` grammar for this pipeline: `||`, `&&`,
// bare `$VAR`, and `==` / `!=` / `=~` against a variable, a string, or a regex.
function matches(expression, env) {
  const value = (token) =>
    token.startsWith('$') ? (env[token.slice(1)] ?? '') : token.replace(/^"(.*)"$/, '$1');
  return expression.split('||').some((any) =>
    any.split('&&').every((term) => {
      const [left, op, right] = term.trim().split(/\s+(==|!=|=~)\s+/);
      if (!op) return value(left) !== '';
      if (op === '=~') return new RegExp(right.replace(/^\/(.*)\/$/, '$1')).test(value(left));
      return (value(left) === value(right)) === (op === '==');
    }),
  );
}

// `changes:` against the push's changed paths (env.CHANGED). GitLab's globs,
// as far as this pipeline uses them: `**` spans directories, `*` does not.
function changed(patterns, env) {
  const toRegExp = (glob) =>
    new RegExp(
      `^${glob
        .replace(/[.+^${}()|[\]\\]/g, '\\$&')
        .replace(/\*\*\//g, '\u0000')
        .replace(/\*/g, '[^/]*')
        .replace(/\u0000/g, '(?:.*/)?')}$`,
    );
  return (env.CHANGED ?? []).some((path) => patterns.some((glob) => toRegExp(glob).test(path)));
}

function firstRule(job, env) {
  const rules = rulesOf(job);
  if (!rules) return {};
  return expand(rules).find(
    (r) => (r.if === undefined || matches(r.if, env)) && (!r.changes || changed(r.changes, env)),
  );
}

// What GitLab does with a job: 'never', 'on_success', 'manual', ...
function outcome(job, env) {
  const rule = firstRule(job, env);
  return rule ? (rule.when ?? 'on_success') : 'never';
}

const MAIN = { CI_COMMIT_BRANCH: 'main', CI_DEFAULT_BRANCH: 'main' };
const PUSH = { ...MAIN, CI_PIPELINE_SOURCE: 'push', CHANGED: ['src/app.ts'] };
const RELEASE_PUSH = { ...PUSH, CHANGED: ['release-notes/v2.0.6.md', 'src/app.ts'] };
// GitLab sets no CI_COMMIT_BRANCH in a merge request pipeline.
const MERGE_REQUEST = {
  CI_DEFAULT_BRANCH: 'main',
  CI_PIPELINE_SOURCE: 'merge_request_event',
  CHANGED: ['src/app.ts'],
};
const RELEASE_BUILD = { ...MAIN, CI_PIPELINE_SOURCE: 'api', RELEASE_BUILD: '1' };
const PUBLISH_JOBS = [
  'publish:ios',
  'publish:ios:appstore',
  'publish:android',
  'release',
  'publish:website-post',
  'update-fdroid',
  'pkg-futoinfra:prep',
  'pkg-futoinfra:trigger',
];

describe('a main push', () => {
  it('builds and uploads a TestFlight build on every push', () => {
    expect(outcome(config['build:ios-native'], PUSH)).toBe('on_success');
    expect(outcome(config['publish:ios:main'], PUSH)).toBe('on_success');
    expect(config['publish:ios:main'].needs).toContainEqual({
      job: 'build:ios-native',
      artifacts: true,
    });
  });

  it('offers the build as a button on a main pipeline started from the UI', () => {
    expect(outcome(config['build:ios-native'], { ...MAIN, CI_PIPELINE_SOURCE: 'web' })).toBe(
      'manual',
    );
  });

  it('still builds the IPA automatically on a prerelease tag', () => {
    expect(
      outcome(config['build:ios-native'], {
        CI_COMMIT_TAG: 'v1.2.3-1',
        CI_PIPELINE_SOURCE: 'push',
      }),
    ).toBe('on_success');
    const tag = {
      CI_COMMIT_TAG: 'v1.2.3-1',
      CI_DEFAULT_BRANCH: 'main',
      CI_PIPELINE_SOURCE: 'push',
    };
    expect(outcome(config['publish:ios:main'], tag)).toBe('never');
  });
});

describe('a prerelease tag', () => {
  const TAG = { CI_COMMIT_TAG: 'v2.0.6-1', CI_DEFAULT_BRANCH: 'main', CI_PIPELINE_SOURCE: 'push' };

  it('uploads its IPA to TestFlight after the full gate', () => {
    for (const name of ['build:ios-native', 'release:gate', 'publish:ios:prerelease']) {
      expect(outcome(config[name], TAG), name).toBe('on_success');
    }
    const job = config['publish:ios:prerelease'];
    expect(job.needs).toContainEqual({ job: 'release:gate', artifacts: false });
    expect(job.needs).toContainEqual({ job: 'build:ios-native', artifacts: true });
    // resource_group (one altool upload at a time) comes from publish:ios:main.
    expect(job.extends).toBe('publish:ios:main');
    expect(config['publish:ios:main'].resource_group).toBe('ios-testflight');
  });

  it('never uploads from main or a release pipeline', () => {
    for (const env of [PUSH, RELEASE_PUSH, RELEASE_BUILD, { ...MAIN, CI_PIPELINE_SOURCE: 'web' }]) {
      expect(outcome(config['publish:ios:prerelease'], env)).toBe('never');
    }
    for (const name of ['publish:ios:main', ...PUBLISH_JOBS]) {
      expect(outcome(config[name], TAG), name).toBe('never');
    }
  });
});

describe('a release pipeline', () => {
  it('starts from the push that adds release-notes, or RELEASE_BUILD=1', () => {
    for (const env of [RELEASE_PUSH, RELEASE_BUILD]) {
      expect(outcome(config['check:release-notes'], env)).toBe('on_success');
      expect(outcome(config['release:gate'], env)).toBe('on_success');
      expect(outcome(config['ship'], env)).toBe('manual');
    }
    expect(outcome(config['ship'], PUSH)).toBe('never');
    expect(outcome(config['release:gate'], PUSH)).toBe('never');
  });

  it('holds every publish job behind ship, and none run on an ordinary push', () => {
    // `ship` is `when: manual` with no allow_failure, so it blocks what needs it.
    expect(firstRule(config['ship'], RELEASE_PUSH).allow_failure).toBeUndefined();
    for (const name of PUBLISH_JOBS) {
      expect(outcome(config[name], PUSH), name).toBe('never');
      expect(outcome(config[name], RELEASE_PUSH), name).toBe('on_success');
    }
    const needs = (name) => config[name].needs.map((n) => n.job ?? n);
    expect(needs('ship')).toContain('release:gate');
    expect(needs('release')).toContain('ship');
    // `release` creates the tag that claims the version; stores wait for it.
    for (const name of ['publish:ios', 'publish:android']) expect(needs(name)).toContain('release');
    expect(needs('publish:ios:appstore')).toContain('publish:ios');
    expect(config['ship'].resource_group).toBe('stable-release');
    expect(config['release'].resource_group).toBe('stable-release');
  });

  it('runs every gate job and the store builds, blocking', () => {
    for (const name of config['release:gate'].needs.map((n) => n.job ?? n)) {
      const rule = firstRule(config[name], RELEASE_PUSH);
      expect(rule, name).toBeTruthy();
      expect(rule.when ?? 'on_success', name).toBe('on_success');
      expect(rule.allow_failure, name).toBeUndefined();
    }
  });

  it('leaves out jobs that would upload, block or go red outside the gate', () => {
    for (const name of [
      'publish:ios:main',
      'test:rust:windows',
      'build:ci-android-image',
      'build:ci-test-image',
    ]) {
      expect(outcome(config[name], RELEASE_PUSH), name).toBe('never');
      expect(outcome(config[name], { ...RELEASE_BUILD, CI_PIPELINE_SOURCE: 'web' }), name).toBe(
        'never',
      );
    }
  });

  it('is not auto-canceled by the next push once it starts', () => {
    expect(config['check:release-notes'].interruptible).toBe(false);
    expect(config['ship'].interruptible).toBe(false);
  });

  it('hands the resolved version to every job that stamps or publishes it', () => {
    for (const name of [
      'build:android-native',
      'build:ios-native',
      'build:macos',
      'build:linux-packages',
      'build:linux-appimage',
      'build:windows',
      'ship',
      ...PUBLISH_JOBS.filter((n) => n !== 'pkg-futoinfra:trigger'),
    ]) {
      expect(
        config[name].needs.map((n) => n.job ?? n),
        name,
      ).toContain('check:release-notes');
    }
  });

  it('runs no pipeline for a stable tag, which only ship creates', () => {
    const workflow = expand(config.workflow.rules);
    const decide = (env) => {
      const rule = workflow.find((r) => r.if === undefined || matches(r.if, env));
      return rule ? (rule.when ?? 'always') : 'never';
    };
    expect(decide({ CI_COMMIT_TAG: 'v2.0.6' })).toBe('never');
    expect(decide({ CI_COMMIT_TAG: 'v2.0.6-1' })).toBe('always');
    expect(decide(PUSH)).toBe('always');
    expect(decide(MERGE_REQUEST)).toBe('always');
  });
});

describe('a merge request pipeline', () => {
  // Every job, including one that only inherits its script or is a trigger.
  const GLOBAL = ['default', 'variables', 'workflow', 'stages', 'include'];
  const jobs = Object.keys(config).filter(
    (name) => !name.startsWith('.') && !GLOBAL.includes(name),
  );
  const running = (env) => jobs.filter((name) => outcome(config[name], env) !== 'never').sort();

  it('runs the unit job alone for a change no other suite covers', () => {
    expect(running(MERGE_REQUEST)).toEqual(['test']);
  });

  it('adds the Rust and catalog suites when the merge request touches their paths', () => {
    expect(running({ ...MERGE_REQUEST, CHANGED: ['Cargo.lock'] })).toEqual([
      'test',
      'test:rust:workspace',
    ]);
    expect(running({ ...MERGE_REQUEST, CHANGED: ['languages/de.json'] })).toEqual([
      'test',
      'test:localization-audit',
    ]);
  });

  it('never starts a build, publish or manual job, whatever the merge request touches', () => {
    // Ignores `changes:`, so no path a merge request could touch is left out.
    const reachable = jobs.filter((name) =>
      expand(rulesOf(config[name]) ?? [{}]).some(
        (r) => r.when !== 'never' && (r.if === undefined || matches(r.if, MERGE_REQUEST)),
      ),
    );
    expect(reachable.sort()).toEqual(['test', 'test:localization-audit', 'test:rust:workspace']);
  });
});
