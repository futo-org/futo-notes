//! The `[[...]]` links in a reply, for the shell to make tappable.

use futo_notes_model::{find_wikilinks, note_id_leaf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyLink {
    /// Byte range of the whole `[[...]]` in the reply.
    pub start: usize,
    pub end: usize,
    /// What to resolve: the text before the first `|`, exactly as written.
    pub target: String,
    /// What to show, as literal text: the alias after `|` when there is one, else the
    /// target's last path component (a note's title is its filename).
    pub label: String,
}

/// Every link in `text`, in order, found by the note rule's occurrence scan.
pub fn reply_links(text: &str) -> Vec<ReplyLink> {
    find_wikilinks(text)
        .into_iter()
        .filter_map(|link| {
            let (target, alias) = match link.target.split_once('|') {
                Some((target, alias)) => (target, Some(alias)),
                None => (link.target.as_str(), None),
            };
            if target.is_empty() {
                return None;
            }
            let label = alias
                .filter(|alias| !alias.is_empty())
                .unwrap_or_else(|| note_id_leaf(target));
            Some(ReplyLink {
                start: link.start,
                end: link.end,
                target: target.to_owned(),
                label: label.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_keep_their_target_exactly_and_label_with_the_title() {
        let text = "See [[Projects/_draft_]], [[Plan|the plan]] and [[ Spaced ]] but not [[|x]].";
        let links = reply_links(text);
        let shown: Vec<_> = links
            .iter()
            .map(|link| {
                (
                    &text[link.start..link.end],
                    link.target.as_str(),
                    link.label.as_str(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("[[Projects/_draft_]]", "Projects/_draft_", "_draft_"),
                ("[[Plan|the plan]]", "Plan", "the plan"),
                ("[[ Spaced ]]", " Spaced ", " Spaced "),
            ]
        );
    }
}
