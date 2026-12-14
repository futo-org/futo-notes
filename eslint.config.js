import eslint from '@eslint/js';
import tseslint from 'typescript-eslint';
import prettier from 'eslint-config-prettier';

export default tseslint.config(
  eslint.configs.recommended,
  ...tseslint.configs.recommended,
  prettier,
  {
    ignores: [
      'dist/*',
      'node_modules/*',
      'src/features/editor/desktop/wasm/*',
      'src/lib/rules-wasm/*',
      'src/features/editor/desktop/wasm.partial-*/*',
      'src/lib/rules-wasm.partial-*/*',
    ],
  },
  {
    rules: {
      '@typescript-eslint/no-explicit-any': 'off',
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
      'max-lines': ['warn', { max: 750, skipBlankLines: true, skipComments: true }],
      'max-lines-per-function': ['warn', { max: 150, skipBlankLines: true, skipComments: true }],
    },
  },
  {
    files: ['src/**/*.test.ts', 'src/**/__mocks__/**', 'src/**/__test__/**'],
    rules: {
      '@typescript-eslint/no-unused-vars': 'off',
    },
  },
  // Test harnesses under tests/ are Node programs (Playwright specs and the
  // .mjs-adjacent TS harnesses), not browser code. They were prettier-checked
  // but never eslint-checked, because `pnpm run lint` only covered
  // `src packages/editor/src` — so a whole harness directory had zero lint
  // coverage while still gating format:check (pc_e27758f0134a).
  {
    files: ['tests/**/*.{ts,mjs,js}'],
    languageOptions: {
      globals: {
        Buffer: 'readonly',
        URL: 'readonly',
        clearTimeout: 'readonly',
        console: 'readonly',
        fetch: 'readonly',
        process: 'readonly',
        setTimeout: 'readonly',
        // The body of a `page.evaluate(...)` is serialized and run in the
        // browser, so a Node harness legitimately mentions `window`.
        window: 'readonly',
      },
    },
    rules: {
      // Harness files are long by nature (a spec is a list of scenarios) and
      // an unused capture in a destructure is idiomatic there.
      'max-lines': 'off',
      'max-lines-per-function': 'off',
      // `_`-prefixed names are deliberate discards here (destructuring a field
      // off, an unused capture group), so ignore vars as well as args.
      '@typescript-eslint/no-unused-vars': [
        'error',
        { argsIgnorePattern: '^_', varsIgnorePattern: '^_' },
      ],
    },
  },

  // Type-checked promise-safety guard for the controller/orchestration layer
  // (`src/**` .ts + Svelte-runes `.svelte.ts`). Unhandled or misused promises —
  // a rejected async left un-awaited, or an async function handed to a
  // void-returning callback — are the "fire-and-forget async" trap behind the
  // move-failure regression. (Svelte template attributes such as
  // `onpick={() => fn()}` are not visible to these rules; mark those handlers
  // with an explicit `void`.)
  {
    files: ['src/**/*.ts'],
    ignores: ['src/**/*.test.ts', 'src/**/__mocks__/**', 'src/**/__test__/**'],
    languageOptions: {
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    rules: {
      '@typescript-eslint/no-floating-promises': 'error',
      '@typescript-eslint/no-misused-promises': ['error', { checksVoidReturn: true }],
    },
  },
);
