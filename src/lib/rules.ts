// The note rules the desktop page asks synchronously — title, folder name, tag, preview and
// image-name rules — answered by the canonical Rust (futo-notes-model), compiled to a small
// wasm module (crates/futo-notes-rules-wasm, built by scripts/build-editor-wasm.mjs).
//
// It is instantiated synchronously while this module loads: about 250 KB, well under the
// 8 MB Chromium (WebView2) allows a main-thread compile, and well under a millisecond to
// compile, so every caller below stays synchronous and nothing waits on I/O (AGENTS.md M1).
import bytes from './rules-wasm/bytes.js';
import * as rust from './rules-wasm/futo_notes_rules_wasm.js';

function decode(base64: string): Uint8Array<ArrayBuffer> {
  const binary = atob(base64);
  const out = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index++) out[index] = binary.charCodeAt(index);
  return out;
}

rust.initSync({ module: decode(bytes) });

export type FilenameIssueKind =
  | 'forbidden_chars'
  | 'leading_dots'
  | 'trailing_dots'
  | 'too_long'
  | 'empty'
  | 'reserved_name'
  | 'depth_exceeded';

export interface FilenameIssue {
  kind: FilenameIssueKind;
  message: string;
}

/** Maximum title length (UTF-16 units, before `.md`). */
export const MAX_TITLE_LENGTH = rust.maxTitleLength();
/** Maximum folder nesting depth from the notes root. */
export const MAX_FOLDER_DEPTH = rust.maxFolderDepth();
/** The title an empty or all-invalid title becomes. */
export const FALLBACK_TITLE = rust.fallbackTitle();
/** Lowercase image extensions the vault accepts. */
export const IMAGE_EXTENSIONS: readonly string[] = Object.freeze(rust.imageExtensions());

export const validateTitle = (title: string): FilenameIssue[] =>
  JSON.parse(rust.validateTitle(title)) as FilenameIssue[];
export const validateFolderName = (name: string): FilenameIssue[] =>
  JSON.parse(rust.validateFolderName(name)) as FilenameIssue[];
/** A typed title as a filename leaf: the store's own sanitizer. */
export const sanitizeFilename = (title: string): string => rust.sanitizeTitle(title);
/** `title` with only the characters a title can never hold removed. */
export const stripForbiddenTitleCharacters = (title: string): string =>
  rust.stripForbiddenTitleCharacters(title);
/** The key two names collide under on disk (case- and normalization-folded). */
export const collisionKey = (name: string): string => rust.collisionKey(name);
export const hasCaseInsensitiveSiblingCollision = (
  name: string,
  siblings: Iterable<string>,
): boolean => rust.hasCaseInsensitiveSiblingCollision(name, [...siblings]);
export const isValidTagName = (name: string): boolean => rust.isValidTagName(name);
export const normalizeTagName = (name: string): string => rust.normalizeTagName(name);
/** A note's tag names, lowercase and without `#`: the store's own list. */
export const noteTags = (content: string): string[] => rust.noteTags(content);
/** The note list's plain-text preview of `content`. */
export const makePreview = (content: string): string => rust.makePreview(content);
export const isImageFilename = (filename: string): boolean => rust.isImageFilename(filename);
