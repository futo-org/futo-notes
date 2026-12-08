//! `dev_console_log`, the debug-only command the webview console reaches stderr through, and so
//! the debug log beside the Rust lines (`dev_log_file.rs`, `just desktop-logs`). The frontend
//! side is `src/lib/platform/installDevConsoleForwarding.ts`.

/// One stderr line per physical line of the console's lines, blank ones included, each marked
/// `[webview]` so it can be told from a Rust line; a stack trace's frames keep the mark too. A bare
/// `\r` ends a line as well: a terminal shows only what follows the last one, which would hide
/// the mark. `lines()` takes `\r\n` as one end but leaves a final bare `\r`.
fn webview_log_lines(lines: &[String]) -> impl Iterator<Item = String> + '_ {
    lines
        .iter()
        .flat_map(|line| line.lines())
        .flat_map(|line| line.trim_end_matches('\r').split('\r'))
        .map(|physical_line| format!("[webview] {physical_line}"))
}

#[tauri::command]
pub(crate) async fn dev_console_log(lines: Vec<String>) {
    for line in webview_log_lines(&lines) {
        futo_notes_core::log_to_stderr!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_physical_line_is_marked_as_the_webview_s() {
        let lines = vec![
            "error: Error: boom\n    at load (main.ts:3:9)".to_string(),
            "log: pasted\rold mac text".to_string(),
            "log: a windows line\r\nand the next\r".to_string(),
            "log: # Title\n\nfirst paragraph".to_string(),
        ];

        assert_eq!(
            webview_log_lines(&lines).collect::<Vec<_>>(),
            [
                "[webview] error: Error: boom",
                "[webview]     at load (main.ts:3:9)",
                "[webview] log: pasted",
                "[webview] old mac text",
                "[webview] log: a windows line",
                "[webview] and the next",
                "[webview] log: # Title",
                "[webview] ",
                "[webview] first paragraph",
            ]
        );
    }
}
