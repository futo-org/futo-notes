import { expect, it } from 'vitest';

import { hostedErrorMessage } from './hostedSyncErrors';

// `ALLOWED_EMAIL_DOMAINS` on the hosted API refuses a new account with
// `error=signup_not_allowed` on the redirect back. It read as "Sign-in was
// cancelled or refused. Try again." — and trying again is refused the same way.
it('a refused sign-up names the email-domain limit, not a cancelled sign-in', () => {
  expect(hostedErrorMessage({ kind: 'signUpNotAllowed' })).toEqual({
    path: 'sync.hosted.errors.signUpNotAllowed',
  });
  expect(hostedErrorMessage({ kind: 'signInRefused', error: 'access_denied' })).toEqual({
    path: 'sync.hosted.errors.signInRefused',
  });
});
