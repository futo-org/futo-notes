import { describe, expect, it } from 'vitest';

import { dependencyBoundaryViolations } from './check-rust-dependency-boundaries.mjs';

// Edges are [from, to, kind?] where kind defaults to a normal dependency
// (cargo metadata encodes normal as `kind: null`); pass 'dev' or 'build' to
// model test-/build-only edges.
function metadata(edges) {
  edges = [
    ['futo-notes-editor', 'serde'],
    ['futo-notes-merge', 'diffy'],
    ['futo-notes-wikilinks', 'serde'],
    ['futo-notes-tags', 'memchr'],
    ['futo-notes-image', 'serde'],
    ['futo-notes-rules-wasm', 'futo-notes-model'],
    ...edges,
  ];
  const names = new Set(edges.flatMap(([from, to]) => [from, to]));
  return {
    packages: [...names].map((name) => ({ id: `${name}@1`, name })),
    resolve: {
      nodes: [...names].map((name) => ({
        id: `${name}@1`,
        deps: edges
          .filter(([from]) => from === name)
          .map(([, to, kind]) => ({ pkg: `${to}@1`, dep_kinds: [{ kind: kind ?? null }] })),
      })),
    },
  };
}

describe('Rust dependency boundaries', () => {
  it('accepts the current portable layering', () => {
    const graph = metadata([
      ['futo-notes-core', 'serde'],
      ['futo-notes-model', 'serde'],
      ['futo-notes-sync', 'futo-notes-core'],
      ['futo-notes-license', 'ring'],
      ['futo-notes-ffi', 'futo-notes-search'],
      ['futo-notes-search', 'tantivy'],
    ]);

    expect(dependencyBoundaryViolations(graph)).toEqual([]);
  });

  it('detects forbidden transitive dependencies from portable crates', () => {
    const graph = metadata([
      ['futo-notes-core', 'helper'],
      ['helper', 'ort'],
      ['futo-notes-model', 'serde'],
      ['futo-notes-sync', 'futo-notes-core'],
      ['futo-notes-ffi', 'futo-notes-search'],
    ]);

    expect(dependencyBoundaryViolations(graph)).toContainEqual({
      root: 'futo-notes-core',
      dependency: 'ort',
      reason: 'portable core crates must stay free of search/ML dependencies',
    });
  });

  it('keeps the pure rule crates free of storage and async runtimes', () => {
    const graph = metadata([
      ['futo-notes-core', 'serde'],
      ['futo-notes-model', 'serde'],
      ['futo-notes-sync', 'serde'],
      ['futo-notes-license', 'serde'],
      ['futo-notes-ffi', 'serde'],
      ['futo-notes-merge', 'tokio'],
    ]);
    expect(dependencyBoundaryViolations(graph)).toContainEqual(
      expect.objectContaining({ root: 'futo-notes-merge', dependency: 'tokio' }),
    );
  });

  it('keeps the note model, which the page runs as wasm, off the native core', () => {
    const graph = metadata([
      ['futo-notes-core', 'futo-notes-model'],
      ['futo-notes-model', 'futo-notes-core'],
      ['futo-notes-sync', 'serde'],
      ['futo-notes-license', 'serde'],
      ['futo-notes-ffi', 'serde'],
    ]);
    expect(dependencyBoundaryViolations(graph)).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ root: 'futo-notes-model', dependency: 'futo-notes-core' }),
        expect.objectContaining({ root: 'futo-notes-rules-wasm', dependency: 'futo-notes-core' }),
      ]),
    );
  });

  it('ignores dev- and build-only dependencies, which never ship', () => {
    const graph = metadata([
      ['futo-notes-core', 'tantivy', 'dev'],
      ['futo-notes-model', 'ort', 'build'],
      ['futo-notes-model', 'helper'],
      ['helper', 'ort', 'dev'],
      ['futo-notes-sync', 'futo-notes-core'],
      ['futo-notes-license', 'tantivy', 'dev'],
      ['futo-notes-ffi', 'serde'],
    ]);

    expect(dependencyBoundaryViolations(graph)).toEqual([]);
  });

  it('rejects native storage dependencies in the WASM editor graph', () => {
    const graph = metadata([
      ['futo-notes-editor', 'helper'],
      ['helper', 'futo-notes-core'],
      ['futo-notes-core', 'serde'],
      ['futo-notes-model', 'serde'],
      ['futo-notes-sync', 'serde'],
      ['futo-notes-license', 'serde'],
      ['futo-notes-ffi', 'serde'],
    ]);
    expect(dependencyBoundaryViolations(graph)).toContainEqual({
      root: 'futo-notes-editor',
      dependency: 'futo-notes-core',
      reason: 'the WASM editor must stay independent of native storage and heavyweight services',
    });
  });

  it('detects inference dependencies behind the FFI facade', () => {
    const graph = metadata([
      ['futo-notes-core', 'serde'],
      ['futo-notes-model', 'serde'],
      ['futo-notes-sync', 'futo-notes-core'],
      ['futo-notes-ffi', 'ort'],
    ]);

    expect(dependencyBoundaryViolations(graph)).toContainEqual({
      root: 'futo-notes-ffi',
      dependency: 'ort',
      reason: 'the native FFI facade must stay free of ORT/SPLADE',
    });
  });
});
