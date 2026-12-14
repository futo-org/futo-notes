/**
 * Canonical list-level tag names for a note — lowercase, WITHOUT the leading
 * `#`: the Rust `futo-notes-model::note_tags` itself (the same list the
 * local-note store's `NoteMeta.tags` carries), so committed cache updates
 * produce the same tag shape as a Rust scan.
 */
export { noteTags } from '$lib/rules';
