//! One linear pass over a page's tokens, without html5ever's tree builder: about how
//! deeply the tree builder would nest the page, and its plain text. The tree builder's
//! time grows with the square of the depth (40,000 nested `<div>`s take 2 s in a release
//! build, a 2 MB page minutes), so a page this pass finds too deep never reaches it.
//!
//! The depth follows the tree builder's main rules: void elements and elements closed by
//! a sibling (`p`, `li`, `td`, `option`, a second `a`) do not nest, a self-closing tag
//! nests except inside SVG or MathML, and markup inside `script`, `style` and the like is
//! text. Every walk down the stack is bounded, so the pass stays linear.
use std::cell::RefCell;
use std::collections::HashMap;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use html5ever::{local_name, LocalName, TokenizerResult};

use super::{BLOCKS, CONTAINERS, DROPPED, DROPPED_ROLES, MAX_DEPTH};

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr", "param", "keygen",
];

/// Elements whose start closes an open `p`.
const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "dialog",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "ul",
];

/// For an element a sibling closes: the open elements it closes, and those that stop the
/// search (a new list or table nests instead).
const SIBLINGS: &[(&str, &[&str], &[&str])] = &[
    ("li", &["li"], &["ul", "ol", "menu", "table"]),
    ("dt", &["dt", "dd"], &["dl", "table"]),
    ("dd", &["dt", "dd"], &["dl", "table"]),
    ("tr", &["tr"], &["table"]),
    ("td", &["td", "th"], &["table"]),
    ("th", &["td", "th"], &["table"]),
    ("thead", &["thead", "tbody", "tfoot"], &["table"]),
    ("tbody", &["thead", "tbody", "tfoot"], &["table"]),
    ("tfoot", &["thead", "tbody", "tfoot"], &["table"]),
    ("option", &["option"], &["select", "datalist"]),
    ("optgroup", &["option", "optgroup"], &["select"]),
    ("a", &["a"], &["td", "th", "table", "caption"]),
    ("nobr", &["nobr"], &["td", "th", "table", "caption"]),
];

pub(super) struct Scan {
    /// The deepest nesting seen, stopping once it passes `MAX_DEPTH`.
    pub deepest: usize,
    pub title: Option<String>,
    /// The text, a line per block element, without dropped or hidden elements' content.
    pub text: String,
}

pub(super) fn scan(html: &str) -> Scan {
    let tokenizer = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    // The sink never pauses the tokenizer (no script runs), so one feed reads it all.
    while !matches!(tokenizer.feed(&input), TokenizerResult::Done) {}
    tokenizer.end();
    let state = tokenizer.sink.state.into_inner();
    let title = state.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = state
        .text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    Scan {
        deepest: state.deepest,
        title: (!title.is_empty()).then_some(title),
        text,
    }
}

#[derive(Default)]
struct Sink {
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    stack: Vec<Open>,
    /// How many of each element are open, so a close tag finds its element without a walk.
    open: HashMap<LocalName, usize>,
    deepest: usize,
    /// Open elements whose content is dropped.
    dropping: usize,
    /// Open `svg` and `math` elements.
    foreign: usize,
    in_title: bool,
    title: String,
    text: String,
    /// What each tag name is, worked out once per name.
    kinds: HashMap<LocalName, Kind>,
}

struct Open {
    name: LocalName,
    drops: bool,
    foreign: bool,
}

/// Which of the lists above a tag name is on.
#[derive(Clone, Copy)]
struct Kind {
    block: bool,
    closes_p: bool,
    void: bool,
    dropped: bool,
    container: bool,
    /// Its `SIBLINGS` entry.
    sibling: Option<usize>,
}

impl Kind {
    fn of(name: &str) -> Self {
        Self {
            block: BLOCKS.contains(&name),
            closes_p: CLOSES_P.contains(&name),
            void: VOID.contains(&name),
            dropped: DROPPED.contains(&name),
            container: CONTAINERS.contains(&name),
            sibling: SIBLINGS.iter().position(|(tag, ..)| *tag == name),
        }
    }
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut state = self.state.borrow_mut();
        match token {
            Token::TagToken(tag) if tag.kind == TagKind::StartTag => return state.start(&tag),
            Token::TagToken(tag) => state.end(&tag.name),
            Token::CharacterTokens(text) if state.in_title => state.title.push_str(&text),
            Token::CharacterTokens(text) if state.dropping == 0 => state.text.push_str(&text),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

impl State {
    fn kind(&mut self, name: &LocalName) -> Kind {
        *self
            .kinds
            .entry(name.clone())
            .or_insert_with(|| Kind::of(name))
    }

    fn start(&mut self, tag: &Tag) -> TokenSinkResult<()> {
        let kind = self.kind(&tag.name);
        if kind.block {
            self.text.push('\n');
        }
        if kind.closes_p && self.is_open(&local_name!("p")) {
            self.close_nearest(&["p"], &["button", "table"]);
        }
        if let Some((_, closes, stops)) = kind.sibling.map(|at| SIBLINGS[at]) {
            if closes
                .iter()
                .any(|name| self.is_open(&LocalName::from(*name)))
            {
                self.close_nearest(closes, stops);
            }
        }
        if kind.void || (tag.self_closing && self.foreign > 0) {
            return TokenSinkResult::Continue;
        }
        let drops = kind.dropped || (kind.container && hidden(tag));
        self.push(&tag.name, drops);
        if self.foreign > 0 {
            return TokenSinkResult::Continue;
        }
        match &*tag.name {
            "title" => {
                self.in_title = true;
                TokenSinkResult::RawData(RawKind::Rcdata)
            }
            "textarea" => TokenSinkResult::RawData(RawKind::Rcdata),
            "script" => TokenSinkResult::RawData(RawKind::ScriptData),
            "style" | "xmp" | "iframe" | "noembed" | "noframes" | "noscript" => {
                TokenSinkResult::RawData(RawKind::Rawtext)
            }
            "plaintext" => TokenSinkResult::Plaintext,
            _ => TokenSinkResult::Continue,
        }
    }

    fn end(&mut self, tag: &LocalName) {
        if self.kind(tag).block {
            self.text.push('\n');
        }
        if *tag == local_name!("title") {
            self.in_title = false;
        }
        if self.is_open(tag) {
            // Each pop undoes a push, so closing stays linear overall.
            while let Some(open) = self.pop() {
                if open.name == *tag {
                    break;
                }
            }
        }
    }

    fn is_open(&self, name: &LocalName) -> bool {
        self.open.get(name).is_some_and(|count| *count > 0)
    }

    fn push(&mut self, name: &LocalName, drops: bool) {
        *self.open.entry(name.clone()).or_default() += 1;
        let foreign = *name == local_name!("svg") || *name == local_name!("math");
        self.dropping += usize::from(drops);
        self.foreign += usize::from(foreign);
        self.stack.push(Open {
            name: name.clone(),
            drops,
            foreign,
        });
        self.deepest = self.deepest.max(self.stack.len().min(MAX_DEPTH + 1));
    }

    fn pop(&mut self) -> Option<Open> {
        let open = self.stack.pop()?;
        if let Some(count) = self.open.get_mut(&open.name) {
            *count -= 1;
        }
        self.dropping -= usize::from(open.drops);
        self.foreign -= usize::from(open.foreign);
        Some(open)
    }

    /// Closes the nearest open element named in `closes`, and everything opened inside
    /// it, unless an element in `stops` comes first. Looks at most `MAX_DEPTH` deep, so
    /// callers check first that one is open at all.
    fn close_nearest(&mut self, closes: &[&str], stops: &[&str]) {
        let found = self
            .stack
            .iter()
            .rev()
            .take(MAX_DEPTH)
            .map(|open| &*open.name)
            .take_while(|name| !stops.contains(name))
            .position(|name| closes.contains(&name));
        if let Some(above) = found {
            for _ in 0..=above {
                self.pop();
            }
        }
    }
}

fn hidden(tag: &Tag) -> bool {
    tag.attrs.iter().any(|attr| match &*attr.name.local {
        "hidden" => true,
        "aria-hidden" => &*attr.value == "true",
        "role" => DROPPED_ROLES.contains(&attr.value.trim()),
        _ => false,
    })
}
