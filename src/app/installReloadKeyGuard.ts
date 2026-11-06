import { isTauri } from '$lib/platform';

// WebView2 reloads the page on F5, Ctrl+R (with or without Shift) and the
// Refresh key, as a browser would. A reload drops everything the page holds, such as a title
// still waiting to save, so the desktop app ignores those keys. The browser
// dev server keeps them.
function isReloadKey(event: KeyboardEvent): boolean {
  if (event.key === 'F5' || event.key === 'BrowserRefresh') return true;
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return false;
  // WebView2 matches the Windows key code, which stays R on a Cyrillic or Greek
  // layout while `key` is that layout's letter.
  return event.key.toLowerCase() === 'r' || event.keyCode === 82;
}

function handleKeydown(event: KeyboardEvent): void {
  if (isReloadKey(event)) event.preventDefault();
}

export function installReloadKeyGuard(): () => void {
  if (!isTauri) return () => {};
  // Capture, so a handler that stops the key on its way up cannot let it through.
  window.addEventListener('keydown', handleKeydown, true);
  return () => window.removeEventListener('keydown', handleKeydown, true);
}
