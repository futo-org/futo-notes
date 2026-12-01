/**
 * The browser the hosted scenarios do not have, and the account controls they
 * cannot reach from inside the app — against futo-notes-server's hosted test
 * stack (`docs/Hosted test stack.md` there; started by
 * scripts/lib/hosted-stack.mjs `startHostedStack`).
 *
 * Sign-in and checkout finish in a browser: the app opens a URL and waits for
 * the outcome. A test process must not pop a real browser onto somebody's
 * desktop, so this follows the URL instead, the way a browser would:
 *
 *   - it follows redirects itself, carrying cookies across them in one flat jar
 *     (the API sets `oidc_state` at the start and wants it at the callback;
 *     cookies are not port-scoped, and the API and mock-oidc are two ports on
 *     127.0.0.1);
 *   - at mock-oidc's `/authorize` form it goes to `/test/authorize` instead,
 *     with the same query plus `sub=` (and `email`, `name`): every new `sub` is
 *     a new account;
 *   - it ends at the app's own redirect — the desktop's loopback listener —
 *     which completes the sign-in in the app;
 *   - a mock checkout page is completed by posting its form back, as its
 *     "Complete checkout" button does.
 *
 * `lapseSubscription` is the stack's `/dev/billing` panel: it acts for the
 * signed-in account, so the harness signs in AS that account with a session of
 * its own. The app never hands a session token out (ADR 0014), and this never
 * asks it for one.
 */

import { createHash, randomBytes } from 'node:crypto';
import { pathToFileURL } from 'node:url';

const MAX_REDIRECTS = 20;

/**
 * Visit [url] as a browser would, finishing whatever it is waiting on as the
 * test user [sub]. Throws on a non-2xx landing, naming the hop that failed, so a
 * scenario says "the callback answered 400" rather than "the wizard timed out".
 *
 * `authTime` (Unix seconds) backdates the sign-in mock-oidc reports, which is
 * how a scenario gets a session too old to delete its account with.
 *
 * @param {string} url
 * @param {{sub?: string, email?: string, authTime?: number}} [as]
 */
export async function visitAsBrowser(url, { sub, email, authTime } = {}) {
  const parsed = new URL(url);
  if (parsed.pathname === '/dev/billing/checkout') return completeMockCheckout(url);
  const jar = new Map();
  let current = url;
  for (let hop = 0; hop <= MAX_REDIRECTS; hop += 1) {
    current = toTestAuthorize(current, sub, email, authTime);
    const response = await get(current, jar);
    const location = response.headers.get('location');
    if (response.status >= 300 && response.status < 400 && location) {
      current = new URL(location, current).toString();
      continue;
    }
    if (!response.ok) {
      const body = (await response.text()).slice(0, 300);
      throw new Error(`browser visit of ${current} answered HTTP ${response.status}: ${body}`);
    }
    return { finalUrl: current, status: response.status };
  }
  throw new Error(`browser visit of ${url} followed more than ${MAX_REDIRECTS} redirects`);
}

/** mock-oidc's form, swapped for its test shortcut when a `sub` is given. */
function toTestAuthorize(url, sub, email, authTime) {
  const parsed = new URL(url);
  if (!parsed.pathname.endsWith('/authorize') || !parsed.searchParams.has('redirect_uri')) {
    return url;
  }
  if (!sub) throw new Error(`${url} is a sign-in form, and no test sub was given to sign in as`);
  parsed.pathname = '/test/authorize';
  parsed.searchParams.set('sub', sub);
  parsed.searchParams.set('email', email ?? `${sub}@example.test`);
  parsed.searchParams.set('name', sub);
  if (authTime !== undefined) parsed.searchParams.set('auth_time', String(authTime));
  return parsed.toString();
}

/** The mock checkout's "Complete checkout": its signed link's query, posted back. */
export async function completeMockCheckout(url) {
  const parsed = new URL(url);
  const form = parsed.search.slice(1);
  parsed.search = '';
  const response = await fetch(parsed, {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded' },
    body: form,
  });
  if (!response.ok) {
    throw new Error(`mock checkout at ${parsed} answered HTTP ${response.status}`);
  }
  return { finalUrl: parsed.toString(), status: response.status };
}

async function get(url, jar) {
  const headers = {};
  const cookie = [...jar].map(([name, value]) => `${name}=${value}`).join('; ');
  if (cookie) headers.cookie = cookie;
  const response = await fetch(url, { redirect: 'manual', headers }).catch((cause) => {
    throw new Error(`browser visit of ${url} failed: ${cause.message}`, { cause });
  });
  for (const line of response.headers.getSetCookie()) {
    const [pair] = line.split(';');
    const separator = pair.indexOf('=');
    if (separator <= 0) continue;
    const name = pair.slice(0, separator).trim();
    const value = pair.slice(separator + 1).trim();
    // A cookie cleared with an empty value is gone, not stored as empty.
    if (value === '') jar.delete(name);
    else jar.set(name, value);
  }
  return response;
}

const base64url = (bytes) => Buffer.from(bytes).toString('base64url');

/**
 * A session of the harness's own on [sub]'s account: an app sign-in with PKCE
 * whose redirect nothing listens on — the code is read off the last hop's
 * `Location` instead — swapped at `/api/auth/oidc/token`. It shows in the
 * account's devices list as "test harness".
 */
export async function harnessSession(apiUrl, sub) {
  const api = apiUrl.replace(/\/$/, '');
  const verifier = base64url(randomBytes(32));
  const redirectUri = 'http://127.0.0.1:9/sign-in';
  const start = new URL(`${api}/api/auth/oidc/start`);
  start.searchParams.set('redirect_uri', redirectUri);
  start.searchParams.set(
    'code_challenge',
    base64url(createHash('sha256').update(verifier).digest()),
  );
  start.searchParams.set('code_challenge_method', 'S256');
  start.searchParams.set('state', 'harness');

  const jar = new Map();
  let current = start.toString();
  for (let hop = 0; hop <= MAX_REDIRECTS; hop += 1) {
    current = toTestAuthorize(current, sub);
    if (current.startsWith(redirectUri)) break;
    const response = await get(current, jar);
    const location = response.headers.get('location');
    if (!(response.status >= 300 && response.status < 400 && location)) {
      throw new Error(`harness sign-in: ${current} answered HTTP ${response.status}`);
    }
    current = new URL(location, current).toString();
  }
  const code = new URL(current).searchParams.get('code');
  if (!code) throw new Error(`harness sign-in for ${sub} came back without a code: ${current}`);
  const response = await fetch(`${api}/api/auth/oidc/token`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ code, code_verifier: verifier, device_name: 'test harness' }),
  });
  if (!response.ok) {
    throw new Error(`harness sign-in token swap answered HTTP ${response.status}`);
  }
  return (await response.json()).token;
}

/**
 * Lapses [sub]'s subscription through the `/dev` panel's billing events, the
 * way a cancellation reaching its period end would: writes then answer `402`.
 */
export async function lapseSubscription(apiUrl, sub) {
  const token = await harnessSession(apiUrl, sub);
  const response = await fetch(`${apiUrl.replace(/\/$/, '')}/dev/billing/events/lapse`, {
    method: 'POST',
    headers: { authorization: `Bearer ${token}` },
  });
  if (!response.ok) {
    const text = (await response.text()).slice(0, 300);
    throw new Error(`POST /dev/billing/events/lapse answered HTTP ${response.status}: ${text}`);
  }
}

// For QA by hand against a running stack, e.g. while driving the app with
// `just puppet`:
//   node tests/lib/hosted-stack-browser.mjs lapse <apiUrl> <sub>
//   node tests/lib/hosted-stack-browser.mjs visit <url> [sub]
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [command, first, second] = process.argv.slice(2);
  const run = {
    lapse: () => lapseSubscription(first, second),
    visit: () => visitAsBrowser(first, { sub: second }),
  }[command];
  if (!run || !first) {
    console.error('usage: hosted-stack-browser.mjs lapse <apiUrl> <sub> | visit <url> [sub]');
    process.exit(2);
  }
  run().then(
    (result) => console.log(JSON.stringify(result ?? { ok: true })),
    (error) => {
      console.error(error.message);
      process.exit(1);
    },
  );
}
