#!/usr/bin/env node
// Resolve the CFBundleShortVersionString (Xcode MARKETING_VERSION) for a native
// iOS build and print it to stdout.
//
//   * On a SemVer release tag (e.g. v1.6.0)      -> that version (1.6.0).
//   * On a prerelease tag (e.g. v1.6.0-1)        -> its X.Y.Z (1.6.0). App
//     Store Connect takes only three integers, and the build number already
//     tells prerelease uploads apart.
//   * Otherwise (main / dogfood builds)          -> the newer of the latest
//     GitLab release and the newest release-notes/ file, with its patch bumped
//     (latest 1.6.0 -> 1.6.1), so main builds read as one patch ahead of the
//     last release in TestFlight.
//
// The release-notes/ file matters while a release waits at `ship`
// (docs/release/shipping.md): its IPA is version 1.6.1 with build N, and Apple
// takes a build of a version only if its build number is higher than every
// earlier upload of that version. A dogfood 1.6.1 build N+1 uploaded meanwhile
// would make the release IPA unuploadable, so dogfood moves on to 1.6.2 as soon
// as 1.6.1's notes land. The build NUMBER (CFBundleVersion) is CI_PIPELINE_IID.
//
// Mirrors the convention in polycentric's tools/expo/resolve-version.js.
// Reads RELEASE_TAG (else CI_COMMIT_TAG), CI_API_V4_URL, CI_PROJECT_ID, CI_JOB_TOKEN.

import { readdirSync } from 'node:fs';

import { newestNotesTag } from './release-version.mjs';

const TAG_PATTERN = /^v(\d+\.\d+\.\d+)/;
const FALLBACK_VERSION = '0.0.1';

// Bump the patch component, dropping any leading `v` and prerelease suffix:
// "1.6.0" -> "1.6.1", "v1.6.0-rc.1" -> "1.6.1", "2" -> "2.0.1".
export function bumpPatch(version) {
  const core = String(version).replace(/^v/, '').split('-')[0];
  const [major = '0', minor = '0', patch = '0'] = core.split('.');
  return `${major}.${minor}.${Number(patch) + 1}`;
}

function newer(a, b) {
  if (!a || !b) return a || b;
  const parts = (v) => v.replace(/^v/, '').split('-')[0].split('.').map(Number);
  const [pa, pb] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) if (pa[i] !== pb[i]) return pa[i] > pb[i] ? a : b;
  return a;
}

// Pure resolution: a release tag maps to its own version; anything else maps to
// the newer of the latest release and the newest release-notes version,
// patch-bumped, or the fallback when neither is known.
export function resolveMarketingVersion({ tag, latestReleaseTag, newestNotesTag = '' }) {
  const tagMatch = (tag ?? '').match(TAG_PATTERN);
  if (tagMatch) return tagMatch[1];
  const base = newer(latestReleaseTag, newestNotesTag);
  if (base) return bumpPatch(base);
  return FALLBACK_VERSION;
}

// Fetch the newest GitLab release's tag. Returns null on any missing input or
// network/API failure so the caller falls back to a safe default.
async function fetchLatestReleaseTag({ apiUrl, projectId, token }) {
  if (!apiUrl || !projectId || !token) return null;
  try {
    const res = await fetch(`${apiUrl}/projects/${projectId}/releases?per_page=1`, {
      headers: { 'JOB-TOKEN': token },
    });
    if (!res.ok) return null;
    const releases = await res.json();
    const latest = Array.isArray(releases) ? releases[0] : null;
    return latest?.tag_name ?? latest?.name ?? null;
  } catch {
    return null;
  }
}

async function main() {
  const tag = process.env.RELEASE_TAG || process.env.CI_COMMIT_TAG || '';
  // Skip the network call entirely on tag builds — the version comes from the tag.
  const latestReleaseTag = TAG_PATTERN.test(tag)
    ? null
    : await fetchLatestReleaseTag({
        apiUrl: process.env.CI_API_V4_URL,
        projectId: process.env.CI_PROJECT_ID,
        token: process.env.CI_JOB_TOKEN,
      });
  const notes = readdirSync(new URL('../release-notes/', import.meta.url));
  const version = resolveMarketingVersion({
    tag,
    latestReleaseTag,
    newestNotesTag: newestNotesTag(notes),
  });
  // The fallback means the releases lookup failed. Harmless for upload ordering
  // (the build number governs that) but the build is mislabeled, so say so
  // rather than shipping 0.0.1 to TestFlight silently.
  if (version === FALLBACK_VERSION && !tag) {
    process.stderr.write(
      `warning: could not resolve the latest release; labeling this build ${FALLBACK_VERSION}\n`,
    );
  }
  process.stdout.write(version);
}

// Run only when invoked directly so the test can import the pure helpers.
if (import.meta.main) {
  main();
}
