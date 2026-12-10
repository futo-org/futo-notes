// Where a `just tauri-dev` instance keeps its app data and its log. Both sit inside the
// checkout, so two worktrees never share them and nothing reaches the release app's data dir
// (docs/rules.md M3), and beside the worktree vault (`notes/`), never in it: a file there syncs and
// shows up as a note.
import path from 'node:path';

/** The app data dir `just tauri-dev` gives this checkout's instance as FUTO_NOTES_DATA_DIR. */
export function devDataDirectory(root) {
  return path.join(root, '.tauri-data');
}

/** The debug app's log of this checkout's latest `just tauri-dev --log` run (dev_log_file.rs), which `just desktop-logs` reads. */
export function devLogFile(root) {
  return path.join(devDataDirectory(root), 'tauri-dev.log');
}
