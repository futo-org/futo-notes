/* The path from the page down to the note being printed, marked for src/styles/print.css, which
 * prints nothing off it. Its first rule finds that path with `:has()`; WebKit before Safari
 * 15.4 has no `:has()` (macOS 11's WKWebView among them) and drops that whole rule, which left
 * the sidebar and the tabs on paper. Its second rule reads these marks instead, so either
 * engine prints the same: the marks name exactly the boxes the `:has()` rule keeps. Set for one
 * export only, never on screen. */

/** On `body` and every element between it and the printed note's `.note-body`. */
export const PRINT_PATH = 'data-print-path';

/** Mark the path from `body` down to the `.note-body` holding `editor`; answers what takes the
 *  marks off again. Marks nothing (and print.css's second rule stays off) when the editor is in
 *  no note body. */
export function markPrintPath(editor: Element): () => void {
  const body = editor.closest('.note-body');
  const marked: Element[] = [];
  for (let at = body?.parentElement; at; at = at.parentElement) {
    if (at === document.documentElement) break;
    at.setAttribute(PRINT_PATH, '');
    marked.push(at);
  }
  return () => {
    for (const element of marked) element.removeAttribute(PRINT_PATH);
  };
}
