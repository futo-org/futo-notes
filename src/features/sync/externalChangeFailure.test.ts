import { beforeEach, describe, expect, it, vi } from 'vitest';

const { reportCaughtError } = vi.hoisted(() => ({ reportCaughtError: vi.fn() }));
vi.mock('$features/system/crashHandler', () => ({ reportCaughtError }));

import { reportExternalChangeFailure } from './externalChangeFailure';

describe('reportExternalChangeFailure', () => {
  beforeEach(() => {
    reportCaughtError.mockClear();
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    vi.spyOn(console, 'error').mockImplementation(() => {});
  });

  it('only logs a save the editor host retries (crash #1882)', () => {
    reportExternalChangeFailure({
      kind: 'saveFailed',
      message: 'Checkpoint("read vault path a.md: Operation canceled (os error 89)")',
    });
    expect(reportCaughtError).not.toHaveBeenCalled();
  });

  it('files any other editor failure as a crash', () => {
    const error = { kind: 'failed', message: 'Editor(InvalidRange)' };
    reportExternalChangeFailure(error);
    expect(reportCaughtError).toHaveBeenCalledWith(error);
  });
});
