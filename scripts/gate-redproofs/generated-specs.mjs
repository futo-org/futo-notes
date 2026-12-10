// Gate red-proofs for the generated toolbar specs and Rust dependency boundaries; listed by ./proofs.mjs.
import { spawnSync } from 'node:child_process';

import { seed, TOOLBAR_SWIFT, TOOLBAR_KOTLIN } from './seed.mjs';

export const GENERATED_SPECS_PROOFS = [
  {
    gate: 'toolbar-spec',
    id: 'hand-edited-generated-file',
    seeded: `appended a line to ${TOOLBAR_SWIFT}`,
    claim: 'a generated native toolbar spec that drifts from the manifest must fail',
    inject: (wt) => seed.append(wt, TOOLBAR_SWIFT, '\n// redproof sentinel hand edit\n'),
    expect: [`${TOOLBAR_SWIFT} is STALE`],
    absent: [`${TOOLBAR_KOTLIN} is STALE`],
    marker: 'claim',
    fix: 'scripts/gen-toolbar-spec.ts --check stopped comparing rendered output against the file on disk — M8 (edit sources, not generated files) is unenforced for the toolbar contract.',
  },
  {
    gate: 'rust-dependency-boundaries',
    id: 'portable-crate-reaches-tantivy',
    seeded: 'added tantivy to crates/futo-notes-core/Cargo.toml (+ refreshed Cargo.lock offline)',
    claim: 'a portable core crate that reaches a search/ML dependency must fail',
    inject: (wt) => {
      seed.replace(
        wt,
        'crates/futo-notes-core/Cargo.toml',
        '[dependencies]\n',
        '[dependencies]\ntantivy = "0.26"\n',
      );
      // A real MR adding this dependency would also commit the lock update;
      // without it `cargo metadata --locked` dies before the gate's own logic
      // runs, which would be a crash, not a detection.
      const refresh = spawnSync('cargo', ['metadata', '--offline', '--format-version=1'], {
        cwd: wt,
        encoding: 'utf8',
        maxBuffer: 64 * 1024 * 1024,
      });
      if (refresh.status !== 0) {
        throw new Error(
          `could not refresh Cargo.lock offline (is tantivy in the local cargo registry cache?):\n${refresh.stderr ?? refresh.error?.message ?? ''}`,
        );
      }
    },
    expect: ['futo-notes-core reaches tantivy'],
    fix: 'scripts/check-rust-dependency-boundaries.mjs stopped walking the resolve graph — the dep-guard that keeps tantivy/ort out of the portable crates (and out of the native FFI facade) is not enforcing anything.',
  },
  {
    gate: 'rust-dependency-boundaries',
    id: 'wasm-editor-reaches-native-core',
    seeded: 'added the native filesystem core to the portable WASM editor',
    claim: 'the portable editor cannot acquire native storage dependencies',
    inject: (wt) => {
      seed.replace(
        wt,
        'crates/futo-notes-editor/Cargo.toml',
        '[dependencies]\n',
        '[dependencies]\nfuto-notes-core = { path = "../futo-notes-core" }\n',
      );
      const refresh = spawnSync('cargo', ['metadata', '--offline', '--format-version=1'], {
        cwd: wt,
        encoding: 'utf8',
        maxBuffer: 64 * 1024 * 1024,
      });
      if (refresh.status !== 0) throw new Error(`could not refresh lock: ${refresh.stderr}`);
    },
    expect: ['futo-notes-editor reaches futo-notes-core'],
    fix: 'keep native filesystem ownership in the store host; the WASM session exchanges ordered records only.',
  },
];
