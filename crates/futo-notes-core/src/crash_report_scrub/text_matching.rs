//! Character-level matching shared by the rules: separators, name
//! boundaries, and the spellings of an absolute directory.

/// One spelling of an absolute directory to find in text.
pub(super) struct RootForm {
    pub(super) text: String,
    /// A URL spelling: the text is the raw root, matched through
    /// [`match_at_url`], and what follows it may be percent-encoded too.
    pub(super) percent_encoded: bool,
}

pub(super) fn is_token_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

pub(super) fn is_token_character_before(text: &str, index: usize) -> bool {
    text[..index]
        .chars()
        .next_back()
        .is_some_and(is_token_character)
}

pub(super) fn is_separator(character: char) -> bool {
    matches!(character, '/' | '\\')
}

pub(super) fn is_separator_at(text: &str, index: usize) -> bool {
    text[index..].chars().next().is_some_and(is_separator)
}

pub(super) fn skip_separators(text: &str, from: usize) -> usize {
    from + text[from..]
        .chars()
        .take_while(|c| is_separator(*c))
        .map(char::len_utf8)
        .sum::<usize>()
}

/// Whether the character at `index` keeps a file or folder name going, so a
/// match ending there is only a prefix of a longer name.
pub(super) fn continues_name(text: &str, index: usize) -> bool {
    let mut rest = text[index..].chars();
    match rest.next() {
        Some('.') => rest.next().is_some_and(|c| c.is_alphanumeric()),
        Some(c) => c.is_alphanumeric() || c == '_' || c == '-',
        None => false,
    }
}

/// The end of `pattern` matched at `text[start..]`. A separator in the
/// pattern matches either separator, and past its first character a run of
/// them (an escaped `C:\\Users` path); a leading one matches exactly one, so
/// `file:///Users` is matched from its last slash.
pub(super) fn match_at(
    text: &str,
    start: usize,
    pattern: &str,
    case_insensitive: bool,
) -> Option<usize> {
    match_at_spelling(text, start, pattern, case_insensitive, false)
}

/// [`match_at`] over a URL spelling: each pattern character may also appear
/// as the `%XX` bytes of its UTF-8, whichever characters the writer chose to
/// escape. `encodeURI`, the `url` crate and WebKit leave `(` and `)` raw where
/// `encodeURIComponent` does not, and one fixed escape set would miss the rest.
pub(super) fn match_at_url(
    text: &str,
    start: usize,
    pattern: &str,
    case_insensitive: bool,
) -> Option<usize> {
    match_at_spelling(text, start, pattern, case_insensitive, true)
}

fn match_at_spelling(
    text: &str,
    start: usize,
    pattern: &str,
    case_insensitive: bool,
    url_escapes: bool,
) -> Option<usize> {
    let mut position = start;
    for expected in pattern.chars() {
        if is_separator(expected) && position > start {
            let end = skip_separators(text, position);
            if end == position {
                return None;
            }
            position = end;
            continue;
        }
        let actual = text[position..].chars().next()?;
        let equal = actual == expected
            || (is_separator(actual) && is_separator(expected))
            || (case_insensitive && actual.to_lowercase().eq(expected.to_lowercase()));
        if equal {
            position += actual.len_utf8();
        } else if url_escapes {
            position = skip_escaped(text, position, expected)?;
        } else {
            return None;
        }
    }
    Some(position)
}

/// The end of `character` written as `%XX` bytes at `text[position..]`.
fn skip_escaped(text: &str, position: usize, character: char) -> Option<usize> {
    let mut buffer = [0; 4];
    let mut end = position;
    for byte in character.encode_utf8(&mut buffer).bytes() {
        let escape = text.as_bytes().get(end..end + 3)?;
        let hex = std::str::from_utf8(&escape[1..]).ok()?;
        if escape[0] != b'%' || u8::from_str_radix(hex, 16).ok()? != byte {
            return None;
        }
        end += 3;
    }
    Some(end)
}

/// The raw and, when it differs, the percent-encoded spelling of `root`.
/// A root that is empty or only separators matches nothing.
pub(super) fn root_forms(root: &str) -> Vec<RootForm> {
    let root = root.trim_end_matches(is_separator);
    if root.is_empty() {
        return Vec::new();
    }
    let mut forms = vec![RootForm {
        text: root.to_owned(),
        percent_encoded: false,
    }];
    let slashed = root.replace('\\', "/");
    if percent_encode(&slashed) != slashed {
        forms.push(RootForm {
            text: slashed,
            percent_encoded: true,
        });
    }
    forms
}

/// The `file://` URL spelling of a path: every byte outside the unreserved
/// set and `/`, `:` becomes `%XX`.
pub(super) fn percent_encode(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `C:\…`, `C:/…` or a `\\server\share` UNC path: compared case-insensitively.
pub(super) fn is_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && is_separator(char::from(bytes[2])))
        || path.starts_with("\\\\")
}

/// `encodeURIComponent`'s spelling of `text`, or `None` when it encodes
/// nothing (then the raw spelling already covers it).
pub(super) fn component_encode(text: &str) -> Option<String> {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if is_component_safe(byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    (encoded != text).then_some(encoded)
}

/// Bytes `encodeURIComponent` leaves as they are.
fn is_component_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte)
}

/// `text` with each URL run that starts with `encoded_root` (a Tauri asset
/// URL: `asset://localhost/%2FUsers%2F…`) percent-decoded, so the ordinary
/// vault rule sees a plain path. The run is every character an encoded URL
/// can hold.
pub(super) fn decode_component_encoded_urls(
    text: &str,
    encoded_root: &str,
    case_insensitive: bool,
) -> String {
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut index = 0;
    while index < text.len() {
        if match_at(text, index, encoded_root, case_insensitive).is_none() {
            index += text[index..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let run_end = index
            + text[index..]
                .bytes()
                .take_while(|byte| is_component_safe(*byte) || *byte == b'%')
                .count();
        output.push_str(&text[cursor..index]);
        output.push_str(&percent_decode(&text[index..run_end]));
        cursor = run_end;
        index = run_end;
    }
    output.push_str(&text[cursor..]);
    output
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}
