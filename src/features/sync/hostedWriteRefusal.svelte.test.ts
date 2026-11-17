import { beforeEach, describe, expect, it } from 'vitest';

import { currentWriteRefusal, recordWriteRefusal } from './hostedWriteRefusal.svelte';

describe('the last cycle write refusal', () => {
  beforeEach(() => recordWriteRefusal(null));

  it('starts with nothing to say', () => {
    expect(currentWriteRefusal()).toBeNull();
  });

  it('remembers what the last cycle answered', () => {
    recordWriteRefusal('subscriptionRequired');
    expect(currentWriteRefusal()).toBe('subscriptionRequired');
  });

  // The reason it is recorded on EVERY cycle rather than only on a refused
  // one: resubscribing has to clear the banner on its own.
  it('is cleared by the next cycle that was not refused', () => {
    recordWriteRefusal('subscriptionRequired');
    recordWriteRefusal(null);
    expect(currentWriteRefusal()).toBeNull();
  });
});
