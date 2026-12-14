//! HTML to Markdown-ish text: links kept with absolute URLs; scripts, styles, navigation,
//! forms, media and hidden elements dropped.
use std::sync::{Arc, Mutex, PoisonError};

use htmd::element_handler::{Context, ContextKind, Element, HandlerResult, Handlers};
use htmd::node::Node;
use htmd::options::Options;
use htmd::HtmlToMarkdown;
use reqwest::Url;

/// Links kept per page, for the seen-URL list.
const LINK_CAP: usize = 300;

const DROPPED: &[&str] = &[
    "head", "script", "style", "noscript", "template", "nav", "footer", "aside", "form", "button",
    "input", "select", "textarea", "svg", "canvas", "iframe", "object", "embed", "img", "picture",
    "video", "audio",
];

/// Containers checked for `hidden`, `aria-hidden` and a navigation-like `role`.
const CONTAINERS: &[&str] = &[
    "div", "section", "header", "ul", "ol", "li", "table", "span", "p", "dl",
];

const DROPPED_ROLES: &[&str] = &[
    "navigation",
    "search",
    "menu",
    "menubar",
    "banner",
    "contentinfo",
    "complementary",
    "dialog",
];

pub(super) struct Converted {
    pub title: Option<String>,
    pub text: String,
    pub links: Vec<String>,
}

pub(super) fn convert(html: &str, page: &Url) -> Converted {
    let Ok(tree) = HtmlToMarkdown::new().html_to_tree(html) else {
        return Converted {
            title: None,
            text: String::new(),
            links: Vec::new(),
        };
    };
    let root = tree.root();
    let base = root
        .find(|node| node.tag_name() == Some("base"))
        .and_then(|node| node.attr("href").and_then(|href| page.join(&href).ok()))
        .unwrap_or_else(|| page.clone());
    let title = root
        .find(|node| node.tag_name() == Some("title"))
        .map(|node| text_of(&node))
        .filter(|title| !title.is_empty());

    let links = Arc::new(Mutex::new(Vec::<String>::new()));
    let collected = links.clone();
    let here = super::normalize(page.as_str()).and_then(|url| Url::parse(&url).ok());
    let here = here.unwrap_or_else(|| page.clone());
    let converter = HtmlToMarkdown::builder()
        .options(Options {
            pad_table_cells: false,
            ..Options::default()
        })
        .skip_tags(DROPPED.to_vec())
        .add_handler(
            CONTAINERS.to_vec(),
            |handlers: &dyn Handlers, element: &Element| {
                if is_hidden(element.node) {
                    None
                } else {
                    handlers.fallback(element)
                }
            },
        )
        .add_handler(
            vec!["a"],
            move |handlers: &dyn Handlers, element: &Element| {
                anchor(handlers, element, &here, &base, &collected)
            },
        )
        .build();
    let main = root.find(|node| node.tag_name() == Some("main"));
    let text = match &main {
        Some(main) => converter.convert(main),
        None => converter.convert(&tree),
    }
    .unwrap_or_default();
    let links = std::mem::take(&mut *links.lock().unwrap_or_else(PoisonError::into_inner));
    Converted {
        title,
        text: squeeze_blank_lines(&text),
        links,
    }
}

fn is_hidden(node: &Node<'_>) -> bool {
    let role = node.attr("role");
    node.attr("hidden").is_some()
        || node.attr("aria-hidden").as_deref() == Some("true")
        || role.is_some_and(|role| DROPPED_ROLES.contains(&role.trim()))
}

/// `[text](absolute url)`, or just the text for a link that is not http(s), points into
/// the page itself, or is a new URL past the first `LINK_CAP`. A language switcher
/// (`hreflang`) is dropped. A URL shown is in `links` exactly as written, so the model
/// can pass it back to fetch_page: the result never shows a link it cannot open.
fn anchor(
    handlers: &dyn Handlers,
    element: &Element,
    page: &Url,
    base: &Url,
    links: &Mutex<Vec<String>>,
) -> Option<HandlerResult> {
    if element.node.attr("hreflang").is_some() {
        return None;
    }
    let inline = Context {
        kind: ContextKind::Inline,
        ..element.context
    };
    let content = handlers.walk_children_content(element.node, inline);
    let target = element
        .node
        .attr("href")
        .and_then(|href| base.join(href.trim()).ok())
        .and_then(|url| super::normalize(url.as_str()));
    let Some(target) = target.filter(|target| target != page.as_str()) else {
        return Some(content.into());
    };
    let mut links = links.lock().unwrap_or_else(PoisonError::into_inner);
    if !links.contains(&target) {
        if links.len() >= LINK_CAP {
            return Some(content.into());
        }
        links.push(target.clone());
    }
    let label = content.trim();
    if label.is_empty() {
        return Some(String::new().into());
    }
    Some(format!("[{label}]({target})").into())
}

fn text_of(node: &Node<'_>) -> String {
    let mut out = String::new();
    for child in node.children().iter() {
        if let Some(text) = child.text() {
            out.push_str(&text);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most one blank line in a row, no trailing spaces, no empty list items.
fn squeeze_blank_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if matches!(line.trim_start(), "*" | "-" | "+") {
            continue;
        }
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_owned()
}
