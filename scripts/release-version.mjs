#!/usr/bin/env node
// Name the version a pipeline builds, and refuse a release that cannot ship.
//
//   node scripts/release-version.mjs --write-env release.env
//
// The first job of every release pipeline (`check:release-notes`) runs this and
// hands the result to the rest of the pipeline as a dotenv report:
//
//   RELEASE_TAG=v2.0.6
//   RELEASE_VERSION=2.0.6
//
// Where the version comes from:
// - A prerelease tag pipeline (v2.0.6-1): the tag. Those still build from the tag.
// - A release pipeline on main: the ONE release-notes/vX.Y.Z.md with no tag yet.
//   A release is the push that adds that file (docs/release/shipping.md); the
//   `release` job tags it once `ship` is pressed, and a tagged version has
//   shipped. None, or more than one, is an error, as is a version not newer
//   than the newest shipped one.
//
// Stable versions also get their notes checked here, in the pipeline's first
// minute: the notes are the App Store and Play copy, and there is no console
// step after this to fix them in.
//
// Exit 1, with the reason on stderr, when there is nothing shippable to build.

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

import {
  STABLE_TAG_PATTERN,
  parseReleaseNotes,
  releaseNotesPath,
  validateReleaseNotes,
} from './lib/release-notes.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

function compareSemver(a, b) {
  const pa = a.slice(1).split('.').map(Number);
  const pb = b.slice(1).split('.').map(Number);
  for (let i = 0; i < 3; i += 1) if (pa[i] !== pb[i]) return pa[i] - pb[i];
  return 0;
}

// The newest stable version with a release-notes file, or '' when there is none.
export function newestNotesTag(names) {
  const tags = names
    .filter((name) => /^v\d+\.\d+\.\d+\.md$/.test(name))
    .map((name) => name.replace(/\.md$/, ''));
  return tags.sort(compareSemver).at(-1) ?? '';
}

function stableTags(names) {
  return names
    .filter((name) => /^v\d+\.\d+\.\d+\.md$/.test(name))
    .map((name) => name.replace(/\.md$/, ''))
    .sort(compareSemver);
}

// `remoteTags` is every tag name on the remote; injected so tests need no network.
// `overrideTag` is RELEASE_TAG as this job sees it on a main pipeline: it must be
// empty there, or someone set it by hand and every later job would read that
// value instead of the one checked here.
export function resolveRelease({
  commitTag = '',
  overrideTag = '',
  notesNames,
  readNotes,
  remoteTags,
}) {
  const problems = [];
  let tag = commitTag;
  if (!commitTag) {
    if (overrideTag) {
      problems.push(
        `RELEASE_TAG=${overrideTag} was set on this pipeline. The release version comes only ` +
          'from release-notes/; run the pipeline without that variable.',
      );
    }
    const tagged = new Set(remoteTags);
    const newestShipped = [...tagged]
      .filter((t) => STABLE_TAG_PATTERN.test(t))
      .sort(compareSemver)
      .at(-1);
    const pending = stableTags(notesNames).filter((t) => !tagged.has(t));
    if (pending.length === 0) {
      problems.push(
        'Every release-notes/ version is already tagged, so there is nothing to ship. A release ' +
          "adds release-notes/ for a NEW version; editing a shipped version's notes changes nothing.",
      );
    } else if (pending.length > 1) {
      problems.push(
        `More than one release-notes/ version has no tag (${pending.join(', ')}): a release ` +
          'pipeline builds exactly one. Remove or rename the extra file.',
      );
    } else {
      tag = pending[0];
      if (newestShipped && compareSemver(tag, newestShipped) <= 0) {
        problems.push(`${tag} is not newer than the shipped ${newestShipped}.`);
      }
    }
    if (!tag) return { problems };
  }
  if (STABLE_TAG_PATTERN.test(tag)) {
    let source;
    try {
      source = readNotes(tag);
    } catch {
      problems.push(`Missing ${releaseNotesPath(tag)}: the store copy for ${tag}.`);
    }
    if (source !== undefined)
      problems.push(...validateReleaseNotes(parseReleaseNotes(source), { tag }));
  }
  return { tag, version: tag.slice(1), problems };
}

// A failed lookup throws: it must never read as "nothing is tagged".
function remoteTagNames() {
  const remote = process.env.CI_REPOSITORY_URL || 'origin';
  const out = execFileSync('git', ['ls-remote', '--tags', '--refs', remote], {
    cwd: ROOT,
    encoding: 'utf8',
  });
  return out
    .split('\n')
    .filter(Boolean)
    .map((line) => line.split('refs/tags/')[1]);
}

function main(argv) {
  const at = argv.indexOf('--write-env');
  const envFile = at > -1 ? argv[at + 1] : '';
  if (!envFile) {
    process.stderr.write('usage: node scripts/release-version.mjs --write-env <path>\n');
    process.exit(2);
  }
  const notesDir = join(ROOT, 'release-notes');
  const result = resolveRelease({
    commitTag: process.env.CI_COMMIT_TAG || '',
    overrideTag: process.env.CI_COMMIT_TAG ? '' : process.env.RELEASE_TAG || '',
    notesNames: readdirSync(notesDir),
    readNotes: (tag) => readFileSync(join(ROOT, releaseNotesPath(tag)), 'utf8'),
    remoteTags: process.env.CI_COMMIT_TAG ? [] : remoteTagNames(),
  });
  if (result.problems.length > 0) {
    process.stderr.write(`${result.problems.join('\n')}\n`);
    process.exit(1);
  }
  writeFileSync(envFile, `RELEASE_TAG=${result.tag}\nRELEASE_VERSION=${result.version}\n`);
  process.stdout.write(`Building ${result.tag} (version ${result.version})\n`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
