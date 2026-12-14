export function commandsFor(step, fsTests) {
  const pnpm = (...a) => ['pnpm', ['run', ...a]];
  // The page's Rust as wasm (gitignored): `$lib/rules` imports its bindings, so every
  // whole-program web step needs them built. A no-op when they are current.
  const wasm = ['node', ['scripts/build-editor-wasm.mjs']];
  switch (step.id) {
    case 'arch-gate':
      return [pnpm('check:arch-gate:portable')];
    case 'file-tokens':
      return [['node', ['scripts/check-file-tokens.mjs', '--files', ...step.args]]];
    case 'sync-contract':
      return [pnpm('check:sync-contract')];
    case 'test-rust':
      return [['cargo', ['test', ...step.args.flatMap((p) => ['-p', p])]]];
    case 'rust-conformance':
      return [['cargo', ['test', '-p', 'futo-notes-model', '--test', 'conformance']]];
    case 'test-license':
      return [['cargo', ['test', '-p', 'futo-notes-license']]];
    case 'rust-fmt':
      return [['cargo', ['fmt', '--all', '--check']]];
    case 'clippy':
      return [
        ['cargo', ['clippy', '--workspace']],
        ['node', ['scripts/check-rust-dependency-boundaries.mjs']],
      ];
    case 'eslint':
      return [wasm, pnpm('lint')];
    case 'svelte-check':
      return [wasm, pnpm('check:svelte')];
    case 'prettier':
      return [['node', ['scripts/format.mjs', ...step.args]]];
    case 'vitest':
      if (step.whole) return [pnpm('test:full')];
      return [
        ['node', ['scripts/node-deps.mjs']],
        // The desktop editor's tests, fs-reading so always run, load the real engine.
        wasm,
        [
          'node_modules/.bin/vitest',
          ['related', '--run', '--passWithNoTests', ...new Set([...step.args, ...fsTests])],
        ],
      ];
    case 'tsc':
      return [wasm, ['pnpm', ['exec', 'tsc', '--noEmit']]];
    case 'build':
      return [pnpm('build')];
    default:
      throw new Error(`no command for step ${step.id}`);
  }
}
