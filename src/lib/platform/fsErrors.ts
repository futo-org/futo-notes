// tauri-plugin-fs rejects with "failed to <verb> ... at path: <path> with error: <io::Error>",
// and Rust's io::Error ends in "(os error N)" whatever the OS language. 2 is a missing
// file on every OS; 3 is a missing parent folder on Windows. Only that trailing code
// decides: the path before it can contain any words, and a rejection without a code
// (a scope denial, a timeout) is not a missing file.
const OS_NOT_FOUND = /\(os error [23]\)\s*$/;

export function isNotFound(err: unknown): boolean {
  const text = err instanceof Error ? err.message : typeof err === 'string' ? err : null;
  return text !== null && OS_NOT_FOUND.test(text);
}
