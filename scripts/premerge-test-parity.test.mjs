import { readFileSync } from 'node:fs';

import { CORE_SCHEMA, defineSequenceTag, load } from 'js-yaml';
import { describe, expect, it } from 'vitest';

import {
  justfileSources,
  gitlabPipeline,
  gitlabPipelineSources,
  packageScripts,
  androidInstrumentationScript,
  androidEmulatorScript,
  topLevelBlock,
} from './premerge-test-parity.helpers.mjs';

const gitlabYamlSchema = CORE_SCHEMA.withTags(
  defineSequenceTag('!reference', {
    create: () => [],
    addItem: (carrier, item) => void carrier.push(item),
    identify: () => false,
  }),
);

describe('pre-merge CI routing contracts', () => {
  it('has no duplicate mapping keys in any pipeline file', () => {
    // GitLab keeps the last of two same-named keys without a warning: a stale
    // second `changes:` once replaced main's sync-suite path list.
    for (const [file, source] of Object.entries(gitlabPipelineSources)) {
      expect(() => load(source, { schema: gitlabYamlSchema, filename: file })).not.toThrow();
    }
  });

  it('provisions missing Cirrus tools in every Mac runner shell', () => {
    const jobs = gitlabPipeline.split(/(?=^[^ #\n][^\n]*:\n)/m);
    const cirrusJobs = jobs.filter((job) => job.includes('    - cirrus run '));
    expect(cirrusJobs).toHaveLength(8);
    for (const job of cirrusJobs) {
      expect(job).toContain('    - export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"');
      expect(job).toContain('command -v cirrus || brew install cirruslabs/cli/cirrus');
      expect(job.indexOf('export PATH=')).toBeLessThan(job.indexOf('    - cirrus run '));
    }
  });

  it('records and deletes the VMs every Cirrus job clones on the shared Mac runners', () => {
    // The runners are shared with other teams: a cancelled `cirrus run` once left
    // its VM clone behind, and only VMs the tart shim recorded may be deleted.
    const jobs = gitlabPipeline.split(/(?=^[^ #\n][^\n]*:\n)/m);
    for (const job of jobs.filter((j) => j.includes('    - cirrus run '))) {
      const run = job.indexOf('    - cirrus run ');
      for (const step of [
        '    - bash "$CI_PROJECT_DIR/ci/cirrus-vms.sh" sweep',
        '    - export PATH="$CI_PROJECT_DIR/ci/tart-shim:$PATH"',
      ]) {
        expect(job).toContain(step);
        expect(job.indexOf(step)).toBeLessThan(run);
      }
      expect(job).toMatch(
        /^ {2}after_script:\n {4}- bash "\$CI_PROJECT_DIR\/ci\/cirrus-vms\.sh" cleanup-job$/m,
      );
    }
  });

  it('keeps every Mac runner script line a plain string', () => {
    // An unquoted `echo "X: y"` parses as a mapping, which GitLab rejects.
    for (const [file, source] of Object.entries(gitlabPipelineSources)) {
      const doc = load(source, { schema: gitlabYamlSchema, filename: file }) ?? {};
      for (const [name, job] of Object.entries(doc)) {
        if (!job?.tags?.includes('macscript')) continue;
        for (const key of ['before_script', 'script', 'after_script']) {
          for (const line of job[key] ?? []) expect(typeof line, `${name} ${key}`).toBe('string');
        }
      }
    }
  });

  it('runs the web suite as one CI job', () => {
    // Nothing may exclude a spec from it or re-add a standalone smoke job.
    expect(packageScripts['test:e2e:rest']).not.toContain('--grep-invert');
    expect(gitlabPipeline).not.toMatch(/^test:e2e:smoke:/m);
    expect(topLevelBlock(gitlabPipeline, /^release:gate:$/m)).not.toContain('test:e2e:smoke');
  });

  it('runs the web suite with two Playwright workers', () => {
    expect(packageScripts['test:e2e:rest']).toContain('--workers=2');
  });

  it('puts only short script-only jobs on the light runner tag, never an image or build job', () => {
    // Runner 71 takes $LIGHT_RUNNER_TAG (dind_fast); under load it ran heavy jobs
    // 4-18x slower than 112, so every heavy job stays on $LINUX_RUNNER_TAG.
    expect(gitlabPipeline).toMatch(/^ {2}LIGHT_RUNNER_TAG: dind_fast$/m);
    for (const name of [
      'check:release-notes',
      'test:audit',
      'test:localization-audit',
      'test:puppet-gates',
    ]) {
      const job = topLevelBlock(gitlabPipeline, new RegExp(`^${name}:$`, 'm'));
      expect(job, name).toMatch(/^ {2}tags:\n {4}- \$LIGHT_RUNNER_TAG$/m);
      expect(job, name).not.toContain('extends:');
    }
    for (const name of ['test', 'test:rust:workspace', 'test:e2e:rest', 'build:android-native']) {
      const job = topLevelBlock(gitlabPipeline, new RegExp(`^${name}:$`, 'm'));
      expect(job, name).not.toContain('LIGHT_RUNNER_TAG');
    }
  });

  it('keeps the native Rust cache on one main key that only main and tags write', () => {
    const templates = readFileSync(new URL('../ci/templates.yml', import.meta.url), 'utf8');
    expect(templates).not.toContain('CI_COMMIT_REF_SLUG');
    expect(templates).toContain('key: native-$CARGO_CACHE_EPOCH-$CI_DEFAULT_BRANCH');
  });

  it('keeps the Rust workspace build on the runner disk instead of in a cache archive', () => {
    // Zipping target/ took 43 of the job's 46 minutes (job 297561, v2.0.2).
    const job = topLevelBlock(gitlabPipeline, /^test:rust:workspace:$/m);
    expect(job).toContain('CARGO_TARGET_DIR: $CI_PROJECT_DIR/.ci-persist/rust-workspace/target');
    expect(job).toContain('CARGO_HOME: $CI_PROJECT_DIR/.ci-persist/rust-workspace/cargo-home');
    expect(job).not.toMatch(/cache-cargo/);
    // Every job must spare the folder, or the next job on the slot deletes it.
    expect(gitlabPipeline).toMatch(/^ {2}GIT_CLEAN_FLAGS: -ffdx -e \.ci-persist\/$/m);
    expect(gitlabPipeline).not.toMatch(/^ {4}GIT_CLEAN_FLAGS:/m);
  });

  it('does not cancel manual image rebuilds when a newer pipeline starts', () => {
    const androidImageJob = topLevelBlock(gitlabPipeline, /^build:ci-android-image:$/m);
    const testImageJob = topLevelBlock(gitlabPipeline, /^build:ci-test-image:$/m);

    expect(androidImageJob).toContain('interruptible: false');
    expect(testImageJob).toContain('interruptible: false');
  });

  it('publishes stores and package repos only from release pipelines, after ship', () => {
    // Rule behavior is evaluated in ci-main-push-pipeline.test.mjs; this pins
    // that no publish job can run on a tag pipeline any more.
    for (const jobName of [
      /^publish:ios:$/m,
      /^publish:android:$/m,
      /^publish:ios:appstore:$/m,
      /^release:$/m,
      /^update-fdroid:$/m,
      /^pkg-futoinfra:prep:$/m,
      /^pkg-futoinfra:trigger:$/m,
    ]) {
      const job = topLevelBlock(gitlabPipeline, jobName);
      expect(job).toContain('    - !reference [.release-rules, rules]');
      expect(job).not.toContain('$CI_COMMIT_TAG');
    }
  });

  // RC-65: GitLab and the CI scripts run with pipefail. `producer | grep -q`
  // exits on the first match and SIGPIPEs a producer that still has output to
  // write (141), so the pipeline reads as failed on a true condition. It made
  // the Android JVM-unit-test guard fire falsely on MR !359 (59 result files).
  // Only a producer that emits one small buffer (echo/printf of a short value)
  // is safe; anything else must be pipe-free or consume all input.
  it('has no early-exit `| grep -q` consumer of a multi-buffer producer under pipefail', () => {
    const sources = {
      ...gitlabPipelineSources,
      ...justfileSources,
      'scripts/ci-android-instrumentation.sh': androidInstrumentationScript,
      'scripts/ci-android-emulator.sh': androidEmulatorScript,
    };
    const earlyExitGrep =
      /\|\s*(?:grep|egrep|fgrep|rg)\b[^|\n]*?(?:\s-[a-zA-Z]*q|--quiet|--silent)/;
    /\|\s*(?:grep|egrep|fgrep|rg)\s[^|\n]*?(?:\s-[a-zA-Z]*q|--quiet|--silent)/;
    const smallProducer = /(?:\becho|\bprintf|simctl list devices booted)\b[^|\n]*\|/;
    const offenders = [];
    for (const [file, text] of Object.entries(sources)) {
      text.split('\n').forEach((line, i) => {
        if (!line.trim().startsWith('#') && earlyExitGrep.test(line) && !smallProducer.test(line)) {
          offenders.push(`${file}:${i + 1}: ${line.trim()}`);
        }
      });
    }
    expect(offenders).toEqual([]);
  });

  it('checks the Android JVM unit-test XML without a find | grep pipe', () => {
    const androidJob = topLevelBlock(gitlabPipeline, /^build:android-native:$/m);
    expect(androidJob).toContain("-name 'TEST-*.xml' -type f -print -quit");
  });

  it('keeps CI free of jobs that need a host to themselves', () => {
    // The cross-device sync e2e suites flaked when two runs shared a host and
    // were pinned to a one-job-at-a-time runner; they run by hand now
    // (`pnpm run test:cross-platform`). Jobs must be able to overlap.
    expect(gitlabPipeline).not.toContain('futo_notes_serial');
    // ios-* serialize App Store Connect calls; stable-release serializes `ship`
    // and `release` so two pipelines cannot both claim one version.
    expect(gitlabPipeline).not.toMatch(/^\s+resource_group: (?!ios-|stable-release$)/m);
    expect(gitlabPipeline).not.toMatch(/^test:cross-platform-sync/m);
    const releaseGate = topLevelBlock(gitlabPipeline, /^release:gate:$/m);
    expect(releaseGate).not.toContain('test:cross-platform-sync');
    const ffiJob = topLevelBlock(gitlabPipeline, /^test:rust:ffi-android:$/m);
    expect(ffiJob).toContain('    - $LINUX_RUNNER_TAG');
    expect(ffiJob).not.toContain('resource_group');
  });

  it('runs the Windows Rust tests on main when Rust changes, on a VM it deletes', () => {
    const win = topLevelBlock(gitlabPipeline, /^test:rust:windows:$/m);
    const releaseGate = topLevelBlock(gitlabPipeline, /^release:gate:$/m);
    const buildScript = readFileSync(new URL('../ci/win-build.ps1', import.meta.url), 'utf8');
    const vmScript = readFileSync(new URL('../ci/proxmox-vm.sh', import.meta.url), 'utf8');

    // v2.0.4 (pipeline 41455) was the first run of a Windows-only test.
    expect(win).toContain(
      '    - if: $CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH && $CI_PIPELINE_SOURCE == "push"',
    );
    expect(win).toContain('        - crates/**/*');
    expect(win).toContain('        - ci/windows-test.yml');
    expect(win).not.toContain('CI_COMMIT_TAG');
    expect(win).toContain('    - proxmoxshell');
    expect(win).toContain('-Commit ${CI_COMMIT_SHA} -TestsOnly');
    // The job fails unless the output shows tests that ran and passed (M11).
    expect(win).toContain("'^test result: ok\\. [1-9][0-9]* passed'");
    expect(buildScript).toContain('=== Rust tests passed; -TestsOnly, so no build ===');
    // The VM goes in after_script, which also runs on failure and cancel; a
    // separate cleanup job is skipped when the pipeline is canceled.
    expect(win).toMatch(
      / {2}after_script:\n {4}- \|\n {6}bash "\$CI_PROJECT_DIR\/ci\/proxmox-vm\.sh" destroy "\$VM_NAME"/,
    );
    expect(gitlabPipeline).not.toMatch(/^windows:(provision|cleanup):test:$/m);
    // Deleted by name, never by a remembered VMID, and proven gone.
    expect(vmScript).toContain('select(.name == $name)');
    expect(vmScript).toContain('are still on ${PROXMOX_NODE}');
    // On tags build:windows runs the same tests, gated through windows:sign.
    expect(releaseGate).not.toContain('test:rust:windows');
    expect(releaseGate).toContain('    - job: windows:sign');
  });

  it('sends every Linux job to the office runners through one variable', () => {
    expect(gitlabPipeline).toMatch(
      /^default:\n(?: {2}#.*\n)* {2}tags:\n {4}- \$LINUX_RUNNER_TAG$/m,
    );
    expect(gitlabPipeline).toContain('LINUX_RUNNER_TAG: futo_notes_debian1');
    // No job names a Linux runner tag directly; the outage path (runner 55)
    // is a run-pipeline variable, not an edit.
    expect(gitlabPipeline).not.toMatch(/^ {4}- dind(_fast)?$/m);
  });
  it('claims the version before the release job uploads anything', () => {
    // A second pipeline of the same version must stop before it overwrites the
    // first one's package files (same versioned URLs; GitLab serves the newest).
    const release = topLevelBlock(gitlabPipeline, /^release:$/m);
    const claim = release.indexOf('git ls-remote --tags --refs');
    expect(claim).toBeGreaterThan(-1);
    expect(claim).toBeLessThan(release.indexOf('upload_one target/release/bundle/deb'));
    expect(release).toContain('if [ "$TAG_SHA" != "$CI_COMMIT_SHA" ]; then');
    // A retry keeps an existing Release: recreating it would move its date.
    expect(release).not.toContain('-X DELETE');
  });

  it('uploads release iOS builds to TestFlight only after the version claim, then submits', () => {
    const upload = topLevelBlock(gitlabPipeline, /^publish:ios:$/m);
    const submit = topLevelBlock(gitlabPipeline, /^publish:ios:appstore:$/m);
    const releaseGate = topLevelBlock(gitlabPipeline, /^release:gate:$/m);
    // An upload spends the version: v2.0.4 reached TestFlight a minute before
    // build:windows failed (pipeline 41455), so no store upload precedes ship,
    // and `release` (after ship) claims the version with its tag first.
    expect(upload).toContain('    - job: release\n');
    expect(upload).toContain('    - job: build:ios-native\n');
    expect(upload).toContain('resource_group: ios-testflight');
    expect(submit).toContain('    - job: publish:ios\n');
    // A publish job in the gate would make an Apple outage block every store.
    expect(releaseGate).not.toContain('job: publish:ios');
  });
});
