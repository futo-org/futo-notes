#!/usr/bin/env node
// `just ship` / `just release-build` — the two buttons of a release
// (docs/release/shipping.md).
//
//   just release-build      start a release pipeline on main's current commit
//                           (RELEASE_BUILD=1). Needed only after a fix pushed on
//                           top of the release commit: the push that adds
//                           release-notes/vX.Y.Z.md starts one by itself.
//   just ship <pipeline>    press `ship` on that release pipeline, which
//                           publishes to Play, TestFlight, App Store review, the
//                           GitLab release (and its vX.Y.Z tag), F-Droid, the
//                           package repos and the website. The ID is required,
//                           so what was approved is what ships. Refuses unless
//                           release:gate passed and no newer main pipeline has a
//                           `ship` job: a newer one holds newer code.
//
// Publishing cannot be undone. An agent asks before running `just ship`
// (AGENTS.md, "Stop and ask first"); `just release-build` publishes nothing.
//
// Uses $GITLAB_TOKEN or the glab credential (api scope), like ci-wait.mjs.
import { API, PROJECT, listJobs, makeApi, resolveToken } from './ci-wait.mjs';

const WEB = 'https://gitlab.futo.org/futo-notes/futo-notes';

// candidates: main pipelines newer than or equal to the requested one, newest
// first, each { pipeline, ship, gate } (ship/gate: the job, or null). A release
// pipeline is any pipeline with a `ship` job, whatever state it ended in: a newer
// one that failed still holds newer code than the requested one.
// Returns { pick } or { error }.
export function chooseRelease(candidates, requestedId) {
  const pick = candidates.find((c) => c.pipeline.id === requestedId);
  if (!pick || !pick.ship)
    return { error: `Pipeline ${requestedId} is not a release pipeline on main.` };
  const newer = candidates.find((c) => c.ship && c.pipeline.id > requestedId);
  if (newer) {
    return {
      error:
        `Pipeline ${requestedId} is not the newest release pipeline: ${newer.pipeline.id} ` +
        `(${newer.pipeline.sha.slice(0, 9)}, ship ${newer.ship.status}) is newer and holds newer code.`,
    };
  }
  if (pick.ship.status === 'success' || pick.ship.status === 'running') {
    return { error: `Pipeline ${requestedId} has already shipped (ship: ${pick.ship.status}).` };
  }
  if (!pick.gate || pick.gate.status !== 'success') {
    return {
      error:
        `Pipeline ${requestedId} is not ready: release:gate is ` +
        `${pick.gate?.status ?? 'missing'}. Wait with: just ci-wait ${requestedId}`,
    };
  }
  if (pick.ship.status !== 'manual') {
    return {
      error: `Pipeline ${requestedId}: ship is ${pick.ship.status}, not waiting to be pressed.`,
    };
  }
  return { pick };
}

export function parsePipelineId(arg) {
  if (!/^[1-9]\d*$/.test(arg ?? '')) return null;
  const id = Number(arg);
  return Number.isSafeInteger(id) ? id : null;
}

export function versionFromTrace(trace) {
  return trace.match(/^Building (v\d+\.\d+\.\d+) \(version/m)?.[1] ?? '';
}

async function post(token, path, body) {
  const res = await fetch(`${API}/projects/${PROJECT}${path}`, {
    method: 'POST',
    headers: { 'PRIVATE-TOKEN': token, 'Content-Type': 'application/json' },
    body: JSON.stringify(body ?? {}),
  });
  if (!res.ok) throw new Error(`GitLab API ${res.status} for POST ${path}: ${await res.text()}`);
  return res.json();
}

async function describe(api, pipeline) {
  const jobs = await listJobs(api, pipeline.id);
  const find = (name) => jobs.filter((j) => j.name === name).sort((a, b) => b.id - a.id)[0] ?? null;
  return {
    pipeline,
    ship: find('ship'),
    gate: find('release:gate'),
    notes: find('check:release-notes'),
  };
}

// The requested pipeline, fetched directly, plus every main pipeline newer than it.
async function releaseCandidates(api, requestedId) {
  const requested = await api.json(`/pipelines/${requestedId}`);
  if (requested.ref !== 'main') return [{ pipeline: requested, ship: null, gate: null }];
  const out = [await describe(api, requested)];
  for (let page = 1; ; page++) {
    const batch = await api.json(`/pipelines?ref=main&per_page=100&page=${page}`);
    const newer = batch.filter((p) => p.id > requestedId);
    for (const pipeline of newer) out.push(await describe(api, pipeline));
    if (batch.length < 100 || newer.length < batch.length) break;
  }
  return out.sort((a, b) => b.pipeline.id - a.pipeline.id);
}

async function main() {
  const [cmd, arg, ...extra] = process.argv.slice(2);
  const token = resolveToken();
  const api = makeApi(token);
  if (cmd === 'release-build') {
    const pipeline = await post(token, '/pipeline', {
      ref: 'main',
      variables: [{ key: 'RELEASE_BUILD', value: '1' }],
    });
    process.stdout.write(
      `Release pipeline ${pipeline.id} on ${pipeline.sha.slice(0, 9)}: ${pipeline.web_url}\n` +
        `Wait for it with: just ci-wait ${pipeline.id}   (it ends "manual" when ready to ship)\n`,
    );
    return;
  }
  if (cmd !== 'ship') {
    process.stderr.write('usage: ship.mjs ship <pipeline-id> | ship.mjs release-build\n');
    process.exit(3);
  }
  const requested = extra.length ? null : parsePipelineId(arg);
  if (!requested) {
    process.stderr.write(
      'usage: just ship <pipeline-id> — the release pipeline that was approved (just ci-wait printed it)\n',
    );
    process.exit(3);
  }
  const candidates = await releaseCandidates(api, requested);
  const { pick, error } = chooseRelease(candidates, requested);
  if (error) {
    process.stderr.write(`${error}\n`);
    process.exit(1);
  }
  const version = pick.notes
    ? versionFromTrace(await api.text(`/jobs/${pick.notes.id}/trace`))
    : '';
  const job = await post(token, `/jobs/${pick.ship.id}/play`);
  process.stdout.write(
    `Shipping ${version || '(version: see check:release-notes)'} from ${pick.pipeline.sha.slice(0, 9)}, ` +
      `pipeline ${pick.pipeline.id}: ${WEB}/-/jobs/${job.id}\n` +
      `Follow it with: just ci-wait ${pick.pipeline.id}\n`,
  );
}

if (import.meta.main) {
  main().catch((error) => {
    process.stderr.write(`${error.message}\n`);
    process.exit(3);
  });
}
