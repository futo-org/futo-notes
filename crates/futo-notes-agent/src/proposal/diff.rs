//! Line diff for the proposal card (similar).

use similar::{ChangeTag, TextDiff};

use crate::{DiffKind, DiffLine};

/// Changed lines with 2 lines of context; `Gap` stands for skipped unchanged lines.
pub(super) fn lines(before: &str, after: &str) -> Vec<DiffLine> {
    let diff = TextDiff::from_lines(before, after);
    let groups = diff.grouped_ops(2);
    let old_len = diff.old_len();
    let mut out = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let starts_late = group.first().is_some_and(|op| op.old_range().start > 0);
        if index > 0 || starts_late {
            out.push(gap());
        }
        for op in group {
            for change in diff.iter_changes(op) {
                let kind = match change.tag() {
                    ChangeTag::Equal => DiffKind::Context,
                    ChangeTag::Delete => DiffKind::Removed,
                    ChangeTag::Insert => DiffKind::Added,
                };
                let text = change.value();
                let text = text.strip_suffix('\n').unwrap_or(text);
                let text = text.strip_suffix('\r').unwrap_or(text);
                out.push(DiffLine {
                    kind,
                    text: text.to_owned(),
                });
            }
        }
    }
    let ends_early = groups
        .last()
        .and_then(|group| group.last())
        .is_some_and(|op| op.old_range().end < old_len);
    if ends_early {
        out.push(gap());
    }
    out
}

fn gap() -> DiffLine {
    DiffLine {
        kind: DiffKind::Gap,
        text: String::new(),
    }
}
