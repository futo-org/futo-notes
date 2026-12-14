//! The scrubber prepared from one context: finds vault, home and username
//! spellings in text and applies the rules in order.

use super::relative_path::{extension_ends, render_relative_path, PathKind};
use super::spellings::every_spelling;
use super::text_matching::{
    component_encode, continues_name, decode_component_encoded_urls, is_separator,
    is_token_character, is_token_character_before, is_windows_path, match_at, match_at_url,
    root_forms, skip_separators, RootForm,
};
use super::{
    CrashReportScrubContext, FOLDER_PLACEHOLDER, HOME_PLACEHOLDER, NOTE_PLACEHOLDER,
    SHORTEST_BARE_NAME, USERNAME_PLACEHOLDER, VAULT_PLACEHOLDER,
};
use serde_json::Value;
use std::collections::HashSet;

/// How far a path after the vault root may reach: a known path to
/// `line_end`, the heuristic to `heuristic_end`.
#[derive(Clone, Copy)]
struct PathSpan {
    line_end: usize,
    heuristic_end: usize,
    /// The quote the path opened with, which closes it.
    quote: Option<char>,
}

/// A vault-relative path the vault holds, in the form it takes after a root.
struct KnownPath {
    text: String,
    is_note: bool,
}

pub(super) struct Scrubber {
    case_insensitive: bool,
    vault_roots: Vec<RootForm>,
    home_roots: Vec<RootForm>,
    os_username: Option<String>,
    /// Longest first.
    known_paths: Vec<KnownPath>,
    /// Each vault root spelling as `encodeURIComponent` spells it, `/`
    /// included (a Tauri asset URL), when that differs from the raw root.
    component_encoded_vault_roots: Vec<String>,
    /// (name, placeholder), longest first.
    bare_names: Vec<(String, &'static str)>,
}

impl Scrubber {
    /// `report_text` is the whole report, searched for other spellings of
    /// the vault and home (`spellings`).
    pub(super) fn new(context: &CrashReportScrubContext, report_text: &str) -> Self {
        let case_insensitive = is_windows_path(&context.vault_root);
        let mut known_paths: Vec<KnownPath> = context
            .note_ids
            .iter()
            .map(|id| KnownPath {
                text: format!("{id}.md"),
                is_note: true,
            })
            .chain(context.folder_paths.iter().map(|folder| KnownPath {
                text: folder.clone(),
                is_note: false,
            }))
            .filter(|path| !path.text.is_empty())
            .collect();
        known_paths.sort_by_key(|path| std::cmp::Reverse(path.text.len()));

        let mut seen_names = HashSet::new();
        let mut bare_names: Vec<(String, &'static str)> = Vec::new();
        for (paths, placeholder) in [
            (&context.note_ids, NOTE_PLACEHOLDER),
            (&context.folder_paths, FOLDER_PLACEHOLDER),
        ] {
            for path in paths {
                let name = path.rsplit('/').next().unwrap_or_default();
                if is_matchable_bare_name(name) && seen_names.insert(name) {
                    bare_names.push((name.to_owned(), placeholder));
                }
            }
        }
        bare_names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));

        let vault_root_spellings = every_spelling(
            std::iter::once(&context.vault_root).chain(&context.vault_root_aliases),
            report_text,
        );
        let home_spellings = every_spelling(
            context
                .home_directory
                .iter()
                .chain(&context.home_directory_aliases),
            report_text,
        );

        Self {
            case_insensitive,
            vault_roots: vault_root_spellings
                .iter()
                .flat_map(|root| root_forms(root))
                .collect(),
            home_roots: home_spellings
                .iter()
                .flat_map(|root| root_forms(root))
                .collect(),
            os_username: context
                .os_username
                .clone()
                .filter(|name| !name.is_empty() && !name.contains(is_separator)),
            known_paths,
            component_encoded_vault_roots: vault_root_spellings
                .iter()
                .map(|root| root.trim_end_matches(is_separator))
                .filter(|root| !root.is_empty())
                .filter_map(component_encode)
                .collect(),
            bare_names,
        }
    }

    pub(super) fn scrub_value(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.scrub_paths(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.scrub_value(item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| self.scrub_value(item)),
            _ => {}
        }
    }

    pub(super) fn scrub_message(&self, text: &str) -> String {
        self.scrub_bare_names(&self.scrub_paths(text))
    }

    fn scrub_paths(&self, text: &str) -> String {
        let text = self.scrub_vault_paths(text);
        let text = self.replace_roots(&text, &self.home_roots, HOME_PLACEHOLDER);
        self.scrub_username_segments(&text)
    }

    /// The first vault-root occurrence at or after `from`: (start, end, form).
    fn find_root<'a>(
        &self,
        text: &str,
        from: usize,
        roots: &'a [RootForm],
    ) -> Option<(usize, usize, &'a RootForm)> {
        text[from..].char_indices().find_map(|(offset, _)| {
            let start = from + offset;
            roots.iter().find_map(|root| {
                let end = if root.percent_encoded {
                    match_at_url(text, start, &root.text, self.case_insensitive)?
                } else {
                    match_at(text, start, &root.text, self.case_insensitive)?
                };
                (!continues_name(text, end)).then_some((start, end, root))
            })
        })
    }

    fn replace_roots(&self, text: &str, roots: &[RootForm], placeholder: &str) -> String {
        let mut output = String::with_capacity(text.len());
        let mut cursor = 0;
        while let Some((start, end, _)) = self.find_root(text, cursor, roots) {
            output.push_str(&text[cursor..start]);
            output.push_str(placeholder);
            cursor = end;
        }
        output.push_str(&text[cursor..]);
        output
    }

    fn scrub_vault_paths(&self, text: &str) -> String {
        let mut decoded = text.to_owned();
        for root in &self.component_encoded_vault_roots {
            decoded = decode_component_encoded_urls(&decoded, root, self.case_insensitive);
        }
        let text = decoded.as_str();
        let mut output = String::with_capacity(text.len());
        let mut cursor = 0;
        while let Some((start, root_end, root)) = self.find_root(text, cursor, &self.vault_roots) {
            output.push_str(&text[cursor..start]);
            output.push_str(VAULT_PLACEHOLDER);
            let separator_end = skip_separators(text, root_end);
            if separator_end == root_end {
                cursor = root_end;
                continue;
            }
            output.push_str(&text[root_end..separator_end]);
            let opening_quote = text[..start]
                .chars()
                .next_back()
                .filter(|c| matches!(c, '"' | '\'' | '`'));
            let span = self.path_span(text, separator_end, opening_quote);
            let (relative_end, kind) =
                self.relative_path_end(text, separator_end, span, root.percent_encoded);
            output.push_str(&render_relative_path(
                &text[separator_end..relative_end],
                kind,
            ));
            cursor = relative_end;
        }
        output.push_str(&text[cursor..]);
        output
    }

    /// Where a path after the vault root can end at the latest. A known path
    /// may run to the end of the line (or the next vault root, or for an
    /// unquoted path a character no title holds: a backtick is a legal title
    /// character, so it does not end one); the heuristic stops sooner
    /// for a quoted path, at the line's last copy of the opening quote, so a
    /// title's apostrophe does not cut it short.
    fn path_span(&self, text: &str, from: usize, opening_quote: Option<char>) -> PathSpan {
        let next_root = self
            .find_root(text, from, &self.vault_roots)
            .map_or(text.len(), |(start, ..)| start);
        let line_end = text[from..next_root]
            .char_indices()
            .find(|(_, c)| match opening_quote {
                Some(_) => matches!(c, '\n' | '\r'),
                None => matches!(c, '\n' | '\r' | '\t' | '"' | '<' | '>' | '|' | '\0'),
            })
            .map_or(next_root, |(offset, _)| from + offset);
        let heuristic_end = opening_quote
            .and_then(|quote| text[from..line_end].rfind(quote))
            .map_or(line_end, |offset| from + offset);
        PathSpan {
            line_end,
            heuristic_end,
            quote: opening_quote,
        }
    }

    /// The end of the vault-relative path starting at `from`, and what it
    /// names. A known path wins, longest first; otherwise the heuristic over-
    /// consumes: through the last `.md`, else the last extension, else the
    /// whole span.
    fn relative_path_end(
        &self,
        text: &str,
        from: usize,
        span: PathSpan,
        percent_encoded: bool,
    ) -> (usize, PathKind) {
        let match_known = if percent_encoded {
            match_at_url
        } else {
            match_at
        };
        for known in &self.known_paths {
            let Some(end) = match_known(
                &text[..span.line_end],
                from,
                &known.text,
                self.case_insensitive,
            ) else {
                continue;
            };
            if continues_name(text, end) {
                continue;
            }
            // A folder with more path after it is the parent of something the
            // list does not hold; a shorter known path would stop short too.
            if !known.is_note && text[end..span.heuristic_end.max(end)].contains(is_separator) {
                break;
            }
            // A folder name that only starts a longer file name (`Work` of
            // `Work Confidential.png`) is not the whole path.
            if !known.is_note && !folder_ends_path(text, end, span) {
                continue;
            }
            return (
                end,
                if known.is_note {
                    PathKind::Note
                } else {
                    PathKind::Folder
                },
            );
        }
        let span_end = span.heuristic_end;
        let extension_ends = extension_ends(&text[..span_end], from);
        let end = extension_ends
            .iter()
            .rev()
            .find(|(_, extension)| extension.eq_ignore_ascii_case("md"))
            .or_else(|| extension_ends.last())
            .map_or(span_end, |(end, _)| *end);
        (end, PathKind::Unknown)
    }

    fn scrub_username_segments(&self, text: &str) -> String {
        let Some(username) = &self.os_username else {
            return text.to_owned();
        };
        let mut output = String::with_capacity(text.len());
        let mut cursor = 0;
        for (index, character) in text.char_indices() {
            if index < cursor || !is_separator(character) {
                continue;
            }
            let start = index + character.len_utf8();
            let Some(end) = match_at(text, start, username, self.case_insensitive) else {
                continue;
            };
            if continues_name(text, end) {
                continue;
            }
            output.push_str(&text[cursor..start]);
            output.push_str(USERNAME_PLACEHOLDER);
            cursor = end;
        }
        output.push_str(&text[cursor..]);
        output
    }

    fn scrub_bare_names(&self, text: &str) -> String {
        let present: Vec<&(String, &'static str)> = self
            .bare_names
            .iter()
            .filter(|(name, _)| text.contains(name.as_str()))
            .collect();
        if present.is_empty() {
            return text.to_owned();
        }
        let mut output = String::with_capacity(text.len());
        let mut cursor = 0;
        for (index, _) in text.char_indices() {
            if index < cursor || is_token_character_before(text, index) {
                continue;
            }
            let Some((name, placeholder)) = present.iter().find(|(name, _)| {
                text[index..].starts_with(name.as_str())
                    && !text[index + name.len()..]
                        .chars()
                        .next()
                        .is_some_and(is_token_character)
            }) else {
                continue;
            };
            output.push_str(&text[cursor..index]);
            output.push_str(placeholder);
            cursor = index + name.len();
        }
        output.push_str(&text[cursor..]);
        output
    }
}

/// Whether a known folder matched up to `end` is all of the path: the span
/// ends there, a quoted path's closing quote follows, or an unquoted path is
/// followed by sentence punctuation. Anything else (a space, a bracket, an
/// escape) may be more of the name, and the heuristic then takes it too.
fn folder_ends_path(text: &str, end: usize, span: PathSpan) -> bool {
    let Some(next) = text[end..].chars().next() else {
        return true;
    };
    if end >= span.line_end {
        return true;
    }
    match span.quote {
        Some(quote) => next == quote,
        None => matches!(next, ':' | ',' | ';' | '.' | ')' | ']' | '}' | '!' | '?'),
    }
}

/// A name long enough and distinctive enough to replace where it stands
/// alone in a message: at least four characters and not a plain ASCII word
/// or number. A single word like `error` or `index` cannot be told apart from
/// the message's own vocabulary, so it is left in place; a title with a
/// space, punctuation or a non-ASCII letter (`grocery list`, `Größe`) is
/// replaced wherever it stands as a whole token.
fn is_matchable_bare_name(name: &str) -> bool {
    name.chars().count() >= SHORTEST_BARE_NAME && !name.chars().all(|c| c.is_ascii_alphanumeric())
}
