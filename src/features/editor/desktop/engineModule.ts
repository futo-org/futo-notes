/* Loading the editor engine's WASM module (built into the gitignored ./wasm/ by
 * scripts/build-editor-wasm.mjs) and the module-level calls that need no session. */
import type { ToolbarManifest } from '@futo-notes/editor/wasm-payloads';
import type { RawSession } from './engine';

export interface EngineModule {
  default: () => Promise<unknown>;
  WasmSession: { restore(snapshot: string): RawSession; find_scan(request: string): string };
  external_link_url(destination: string): string | undefined;
  typed_code_block_language(typed: string): string;
  typed_code_block_name(typed: string): string;
  toolbar_manifest(): string;
}

const builds = import.meta.glob<EngineModule>('./wasm/futo_notes_editor.js');
let module: Promise<EngineModule> | undefined;
/** The module once loaded: every engine's, so a line can be read without one at hand. */
let loadedModule: EngineModule | undefined;

export function loadModule(): Promise<EngineModule> {
  module ??= (async () => {
    const load = builds['./wasm/futo_notes_editor.js'];
    if (!load) throw new Error('editor engine not built: run node scripts/build-editor-wasm.mjs');
    const loaded = await load();
    await loaded.default();
    loadedModule = loaded;
    return loaded;
  })();
  return module;
}

/** The address a link's `destination` opens outside the app (the engine's
 *  `external_link_url`: the destination as written, with an allowed scheme); null when it opens
 *  none, or before any engine has loaded. */
export function externalLinkUrl(destination: string): string | null {
  return loadedModule?.external_link_url(destination) ?? null;
}

/** The toolbar manifest every app renders (Rust's `toolbar_manifest`), loading the engine
 *  module first if no note has yet. */
export async function toolbarManifest(): Promise<ToolbarManifest> {
  const loaded = await loadModule();
  return JSON.parse(loaded.toolbar_manifest()) as ToolbarManifest;
}
