//! The table types hosts read and send. The core reads and edits tables
//! (`crate::engine::commands::tables`); views never see pipes or the delimiter
//! row: they receive cells and ask for commands.
mod types;
pub use types::*;

fn trimmed_cell_text(text: &str) -> (usize, &str) {
    let mut rest = text;
    loop {
        let blank = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        match rest[blank..].strip_prefix("\r\n").or_else(|| {
            rest[blank..]
                .strip_prefix('\n')
                .or_else(|| rest[blank..].strip_prefix('\r'))
        }) {
            Some(after) => rest = after,
            None => break,
        }
    }
    let leading = text.len() - rest.len();
    loop {
        let trimmed = rest.trim_end_matches([' ', '\t']);
        match trimmed.strip_suffix("\r\n").or_else(|| {
            trimmed
                .strip_suffix('\n')
                .or_else(|| trimmed.strip_suffix('\r'))
        }) {
            Some(before) => rest = before,
            None => break,
        }
    }
    (leading, rest)
}

/// Plain text pasted into one cell: edge blank lines go, and every other run
/// of whitespace that holds a line break becomes one space. Edge spaces and
/// tabs that do not touch a break are the pasted text.
pub(crate) fn flatten_for_cell(text: &str) -> String {
    flatten_cell_text_at(text, text.len()).0
}

/// Map an offset through the same trimming and whitespace runs as the cell text.
pub(crate) fn flatten_cell_text_at(text: &str, at: usize) -> (String, usize) {
    let (leading, rest) = trimmed_cell_text(text);
    let at = at.saturating_sub(leading).min(rest.len());
    let mut result = String::with_capacity(rest.len());
    let mut mapped = 0;
    let mut characters = rest.char_indices().peekable();
    while let Some((start, character)) = characters.next() {
        let mut end = start + character.len_utf8();
        if character.is_whitespace() {
            while let Some(&(offset, next)) = characters.peek() {
                if !next.is_whitespace() {
                    break;
                }
                end = offset + next.len_utf8();
                characters.next();
            }
        }
        let before = result.len();
        let run = &rest[start..end];
        if run.contains(['\n', '\r']) {
            result.push(' ');
        } else {
            result.push_str(run);
        }
        if at >= start {
            mapped = before + (at - start).min(result.len() - before);
        }
    }
    (result, mapped)
}
