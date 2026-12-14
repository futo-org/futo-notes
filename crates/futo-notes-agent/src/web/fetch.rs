//! fetch_page: one http(s) page as text, with hard limits, public addresses only.
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION};
use reqwest::Url;
use serde_json::json;

use super::{html, WebOutcome};

const TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 3;
const PART_CHARS: usize = 12_000;
pub(super) const RESULT_CAP: usize = 15_500;
/// The title and address shown in a result; the page text gets the rest of the cap.
const TITLE_CHARS: usize = 300;
const URL_CHARS: usize = 2_000;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; FUTO Notes chat)";

/// Which resolved addresses may be reached. `is_public` outside tests.
pub(crate) type Allow = fn(IpAddr) -> bool;

pub(crate) struct FetchRequest {
    pub url: Url,
    pub offset: usize,
}

/// A client that resolves names itself and refuses any name with a non-allowed address,
/// so a redirect or DNS answer cannot reach the local network. No proxy, no automatic
/// redirects (fetch_page follows them itself, checking each hop).
pub(crate) fn fetch_client(allow: Allow) -> Result<reqwest::Client, String> {
    let tls = futo_notes_sync::bundled_roots_client_config().map_err(|error| error.to_string())?;
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .dns_resolver(Arc::new(Resolver { allow }))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(USER_AGENT)
        .build()
        .map_err(|error| error.to_string())
}

struct Resolver {
    allow: Allow,
}

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allow = self.allow;
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if let Some(bad) = addrs.iter().find(|addr| !allow(addr.ip())) {
                return Err(refused(&host, bad.ip()).into());
            }
            if addrs.is_empty() {
                return Err(format!("{} has no address", super::quote_url(&host)).into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

fn refused(host: &str, ip: IpAddr) -> String {
    let host = super::quote_url(host);
    format!("{host} is a private or local address ({ip}); fetch_page only reaches public addresses")
}

/// The scheme, no user name or password, and, for an IP literal (which skips the
/// resolver), the address.
fn check_target(url: &Url, allow: Allow) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "{} is not http or https",
            super::quote_url(url.as_str())
        ));
    }
    if let Some(refusal) = super::credentials_refusal(url) {
        return Err(refusal);
    }
    let Some(host) = url.host_str() else {
        return Err(format!("{} has no host", super::quote_url(url.as_str())));
    };
    // An IPv6 host comes bracketed; a domain does not parse as an address.
    let Ok(ip) = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    else {
        return Ok(());
    };
    if allow(ip) {
        Ok(())
    } else {
        Err(refused(host, ip))
    }
}

enum Kind {
    Html,
    Text,
}

struct Download {
    url: Url,
    kind: Option<Kind>,
    body: Vec<u8>,
    truncated: bool,
}

async fn download(client: &reqwest::Client, url: &Url, allow: Allow) -> Result<Download, String> {
    let mut current = url.clone();
    let mut hops = 0;
    loop {
        check_target(&current, allow)?;
        let response = client
            .get(current.clone())
            .header(ACCEPT, "text/html, text/plain;q=0.9, */*;q=0.1")
            .send()
            .await
            .map_err(describe)?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| format!("HTTP {} without a Location", status.as_u16()))?;
            hops += 1;
            if hops > MAX_REDIRECTS {
                return Err(format!("more than {MAX_REDIRECTS} redirects"));
            }
            current = current.join(location).map_err(|error| {
                let location = super::quote_url(location);
                format!("bad redirect to {location}: {error}")
            })?;
            // The port asked for passed fetch_request; a redirect may keep it.
            let refusal = match super::credentials_refusal(&current) {
                None if current.port() != url.port() => super::port_refusal(&current),
                refusal => refusal,
            };
            if let Some(refusal) = refusal {
                return Err(refusal);
            }
            continue;
        }
        if !status.is_success() {
            return Err(format!("the server answered HTTP {}", status.as_u16()));
        }
        let kind = match response.headers().get(CONTENT_TYPE) {
            None => None,
            Some(value) => Some(kind_of(value.to_str().unwrap_or(""))?),
        };
        let (body, truncated) = read_capped(response, MAX_BYTES).await?;
        return Ok(Download {
            url: current,
            kind,
            body,
            truncated,
        });
    }
}

fn kind_of(content_type: &str) -> Result<Kind, String> {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "text/html" | "application/xhtml+xml" => Ok(Kind::Html),
        "application/json" | "application/xml" => Ok(Kind::Text),
        _ if mime.starts_with("text/") || mime.ends_with("+json") || mime.ends_with("+xml") => {
            Ok(Kind::Text)
        }
        _ => Err(format!(
            "the page is {mime}; fetch_page reads only HTML and text"
        )),
    }
}

/// The body, stopping at `cap` bytes; true when it stopped early.
async fn read_capped(
    mut response: reqwest::Response,
    cap: usize,
) -> Result<(Vec<u8>, bool), String> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(describe)? {
        let room = cap - body.len();
        if chunk.len() >= room {
            body.extend_from_slice(&chunk[..room]);
            let more = chunk.len() > room || response.chunk().await.ok().flatten().is_some();
            return Ok((body, more));
        }
        body.extend_from_slice(&chunk);
    }
    Ok((body, false))
}

/// A reqwest error with its causes, which hold the useful part (a refused address,
/// a timeout, a TLS failure), without the URL: the message around it names the page.
fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = if error.is_timeout() {
        "timed out".to_owned()
    } else {
        error.to_string()
    };
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

/// One page, within `TIMEOUT` from the first lookup to the last byte.
pub(crate) async fn fetch_page(
    client: &reqwest::Client,
    request: FetchRequest,
    allow: Allow,
) -> WebOutcome {
    fetch_page_within(client, request, allow, TIMEOUT).await
}

pub(super) async fn fetch_page_within(
    client: &reqwest::Client,
    request: FetchRequest,
    allow: Allow,
    deadline: Duration,
) -> WebOutcome {
    let asked = super::quote_url(request.url.as_str());
    // One deadline for the whole fetch: every name lookup, redirect hop and the body.
    let page = match tokio::time::timeout(deadline, download(client, &request.url, allow)).await {
        Ok(Ok(page)) => page,
        Ok(Err(error)) => return WebOutcome::error(format!("could not fetch {asked}: {error}")),
        Err(_) => {
            return WebOutcome::error(format!(
                "could not fetch {asked}: timed out after {} seconds",
                deadline.as_secs_f64()
            ))
        }
    };
    if page.body.contains(&0) {
        return WebOutcome::error(format!("{asked} is not a text page"));
    }
    let raw = String::from_utf8_lossy(&page.body);
    let kind = page.kind.unwrap_or_else(|| {
        let head: String = raw.chars().take(1024).collect::<String>().to_lowercase();
        if head.contains("<html") || head.contains("<!doctype html") {
            Kind::Html
        } else {
            Kind::Text
        }
    });
    let (title, text, mut links) = match kind {
        Kind::Html => {
            // Off the async worker: a 2 MB page takes a while to convert, and a stopped
            // run must not wait on it.
            let (html, url) = (raw.into_owned(), page.url.clone());
            match tokio::task::spawn_blocking(move || html::convert(&html, &url)).await {
                Ok(converted) => (converted.title, converted.text, converted.links),
                Err(error) => {
                    return WebOutcome::error(format!("could not read {asked}: {error}"));
                }
            }
        }
        // A text page's URLs are taken from the part returned, below.
        Kind::Text => (None, raw.trim().to_owned(), Vec::new()),
    };
    let plain = matches!(kind, Kind::Text);
    // The page a redirect ended on, in the form fetch_request compares (no #fragment).
    let final_url = super::normalize(page.url.as_str()).unwrap_or_else(|| {
        let mut url = page.url.clone();
        url.set_fragment(None);
        url.into()
    });
    if final_url != request.url.as_str() {
        links.extend(super::normalize(&final_url));
    }
    let title = title.map(|title| super::clip(&title, TITLE_CHARS));
    let shown_url = super::clip(&final_url, URL_CHARS);
    let total = text.chars().count();
    let offset = request.offset.min(total);
    let part = |take: usize| -> String { text.chars().skip(offset).take(take).collect() };
    let (result, take) = super::fit(RESULT_CAP, PART_CHARS, |take| {
        let part = part(take);
        let next = offset + part.chars().count();
        let mut result = json!({
            "url": shown_url,
            "title": title,
            "text": part,
            "offset": offset,
            "total_chars": total,
            "next_offset": (next < total).then_some(next),
        });
        if page.truncated {
            result["truncated"] = json!(format!(
                "The page is larger than {} MB; only the start was read.",
                MAX_BYTES / (1024 * 1024)
            ));
        }
        result.to_string()
    });
    if plain {
        // Exactly the URLs written in the text returned: every one it shows can be opened.
        links.extend(super::urls_in(&part(take)));
    }
    WebOutcome {
        result,
        urls: links,
    }
}
