# AGENTS.md — futo-notes-license

The single owner of every paid-client-license rule; behavior in `docs/spec/license.md`.

- **Nothing that works is gated.** A license adds only the cosmetic inclusions in `license_includes`; never add a licensed-only feature, a limit, or a non-cosmetic inclusion. Shells ask `license_includes`; none keeps a copy.
- Never describe the app as "free to use": FUTO wants you to pay and declines to force you (the Grayjay/FUTO Keyboard framing).
- **Accept both v1 and v2 activations; never remove v2.** A shipped mobile app can't be hot-fixed, so removing v2 turns the server's v2 migration into a store submission.
- **TRIPWIRE:** a v1 signature covers only the key string. If a second `futo-notes`-org product ever mints license keys, drop v1 acceptance in `split_envelope`/`evaluate` and make v2 mandatory.
- Never invent v1 `product`/`issued_at`/`expires_at` (not `now`, not a default). In v2, an absent `expires_at` is an error: reading it as perpetual turns a server bug into a free forever-license.
- `Environment::for_bundle_id` (the `.dev` suffix) is the only dev/prod selector. Never use `cfg!(debug_assertions)`: every shipped and dev FFI build compiles `release-ffi`, so it puts `.dev` phones on the production key. `FUTO_LICENSE_ENV` is the one override; never fetch a public key at runtime.
- Don't length-cap or alphabet-restrict the org prefix: that refuses licenses the server really minted.

## Conformance fixture

`tests/conformance/license.json` (+ `tests/conformance/license/*.json`) is hand-reviewed. Add a vector with a reviewed `expected`, run `node scripts/gen-license-fixture.mjs` (fills keys and signatures, never `expected`), then `just test-rust`; rule changes update goldens in the same commit with the reason. Goldens already catch stale signatures — add no separate staleness guard. Red-proof new goldens: perturb the implementation (flip `>=`, drop the product check) and confirm the run fails naming the vector.
