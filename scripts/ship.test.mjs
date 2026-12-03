import { describe, expect, it } from 'vitest';

import { chooseRelease, parsePipelineId, versionFromTrace } from './ship.mjs';

const candidate = (id, ship, gate = 'success') => ({
  pipeline: { id, sha: `${id}abcdef0123` },
  ship: ship ? { id: id * 10, status: ship } : null,
  gate: gate ? { id: id * 10 + 1, status: gate } : null,
});

describe('ship', () => {
  it('presses ship on the requested pipeline once its gate passed', () => {
    const { pick } = chooseRelease([candidate(3, null), candidate(2, 'manual')], 2);
    expect(pick.pipeline.id).toBe(2);
  });

  it('refuses a pipeline with a newer release pipeline, even a failed one', () => {
    for (const status of ['manual', 'skipped', 'failed']) {
      const { error } = chooseRelease([candidate(3, status, 'failed'), candidate(2, 'manual')], 2);
      expect(error, status).toMatch(/not the newest release pipeline: 3/);
    }
  });

  it('refuses before release:gate has passed', () => {
    expect(chooseRelease([candidate(2, 'manual', 'running')], 2).error).toMatch(
      /release:gate is running/,
    );
    expect(chooseRelease([candidate(2, 'manual', 'failed')], 2).error).toMatch(
      /release:gate is failed/,
    );
  });

  it('refuses a pipeline that already shipped, or is no release pipeline', () => {
    expect(chooseRelease([candidate(2, 'success')], 2).error).toMatch(/already shipped/);
    expect(chooseRelease([candidate(2, null)], 2).error).toMatch(/not a release pipeline/);
  });

  it('takes only a positive pipeline number', () => {
    expect(parsePipelineId('41531')).toBe(41531);
    for (const bad of [
      undefined,
      '',
      '0',
      'typo',
      '12a',
      '-3',
      '123 extra',
      '99999999999999999999',
    ])
      expect(parsePipelineId(bad)).toBeNull();
  });

  it('reads the version check:release-notes printed', () => {
    expect(versionFromTrace('x\nBuilding v2.0.6 (version 2.0.6)\n')).toBe('v2.0.6');
    expect(versionFromTrace('nothing')).toBe('');
  });
});
